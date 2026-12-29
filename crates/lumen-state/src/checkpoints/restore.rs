//! Planning and applying a confirmed rollback.

use super::*;

/// The text of a stored blob, without a byte order mark; `None` when it is not text.
pub(crate) fn decoded(bytes: &[u8]) -> Option<String> {
    lumen_common::text_encoding::decode(bytes)
        .ok()
        .map(|(text, _)| text)
}

/// Write every target, putting the earlier ones back when one of them fails.
pub(crate) fn apply_restore(targets: &[(PathBuf, Option<Vec<u8>>)]) -> Result<(), String> {
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (target, bytes) in targets {
        let previous = match fs::symlink_metadata(target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(lumen_i18n::tr_args(
                    "state.msg.refusing_to_restore_through_symlink_path",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(target.display()))),
                    )],
                ));
            }
            Ok(meta) if meta.is_dir() => {
                return Err(lumen_i18n::tr_args(
                    "state.msg.cannot_restore_a_file_over_directory_path",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(target.display()))),
                    )],
                ));
            }
            Ok(_) => fs::read(target).ok(),
            Err(_) => None,
        };
        let result = match bytes {
            Some(contents) => if let Some(parent) = target.parent()
                && !parent.exists()
            {
                fs::create_dir_all(parent)
            } else {
                Ok(())
            }
            .and_then(|()| lumen_core::fsutil::write_atomic(target, contents)),
            None => match fs::remove_file(target) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            },
        };
        if let Err(err) = result {
            let mut rollback_failed = 0usize;
            for (done, old) in applied.iter().rev() {
                let restored = match old {
                    Some(contents) => user_atomic(done, contents),
                    None => match fs::remove_file(done) {
                        Ok(()) => Ok(()),
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(err) => Err(err),
                    },
                };
                if restored.is_err() {
                    rollback_failed += 1;
                }
            }
            let suffix = if rollback_failed == 0 {
                lumen_i18n::tr("state.msg.earlier_files_were_rolled_back")
            } else {
                lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.rollback_could_not_restore_n_file_s",
                    &[(
                        "n",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&rollback_failed)),
                    )],
                )
            };
            return Err(lumen_i18n::tr_args(
                "state.msg.restore_failed_for_path_err_suffix",
                &[
                    (
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(target.display()))),
                    ),
                    ("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err))),
                    (
                        "suffix",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&suffix)),
                    ),
                ],
            ));
        }
        applied.push((target.clone(), previous));
    }
    Ok(())
}

pub(crate) fn user_atomic(target: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.exists()
    {
        fs::create_dir_all(parent)?;
    }
    lumen_core::fsutil::write_atomic(target, contents)
}

pub(crate) fn object_dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

pub(crate) fn remove_unreferenced(dir: &Path, referenced: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !referenced.contains(&name) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn safe_relative(path: &str) -> bool {
    if path.is_empty()
        || path.len() > MAX_PATH_BYTES
        || path.contains('\0')
        || path.contains('\\')
        || path.starts_with('/')
    {
        return false;
    }
    let mut normal = 0usize;
    for component in Path::new(path).components() {
        match component {
            Component::Normal(name) => {
                let text = name.to_string_lossy();
                let lower = text.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    ".git" | ".lumen" | ".gitmodules" | ".git-credentials" | ".worktreeinclude"
                ) {
                    return false;
                }
                normal += 1;
            }
            _ => return false,
        }
    }
    normal > 0
}

pub(crate) fn workspace_file(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !safe_relative(relative) {
        return Err(lumen_i18n::tr_args(
            "state.msg.unsafe_checkpoint_path_relative",
            &[(
                "relative",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&relative)),
            )],
        ));
    }
    let mut current = root.to_path_buf();
    let components: Vec<_> = Path::new(relative).components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err(lumen_i18n::tr_args(
                "state.msg.unsafe_checkpoint_path_relative",
                &[(
                    "relative",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&relative)),
                )],
            ));
        };
        current.push(name);
        let last = index + 1 == components.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(lumen_i18n::tr_args(
                    "state.msg.refusing_to_restore_through_symlink_relative",
                    &[(
                        "relative",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&relative)),
                    )],
                ));
            }
            Ok(meta) if !last && !meta.is_dir() => {
                return Err(lumen_i18n::tr_args(
                    "state.msg.checkpoint_path_has_a_file_as_a_parent_relative",
                    &[(
                        "relative",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&relative)),
                    )],
                ));
            }
            _ => {}
        }
    }
    Ok(current)
}

impl CheckpointState {
    /// Paths of `paths` whose content now is neither what the restore writes nor what this chat
    /// last left, or which another chat changed after the restore point.
    pub(crate) fn drifted(
        &self,
        session_id: &str,
        workspace: &str,
        base_turn: u64,
        paths: &[RewindPath],
    ) -> Vec<String> {
        let turns = self.session_turns(session_id, workspace);
        paths
            .iter()
            .filter(|path| {
                let Ok(target) = workspace_file(Path::new(workspace), &path.path) else {
                    return false; // refused by the restore itself
                };
                let Ok(now) = crate::restore_guard::disk_hash(&target) else {
                    return true;
                };
                // Work done between two of the turns being undone is in neither end state.
                let mut undone = turns
                    .iter()
                    .filter(|turn| turn.id > base_turn)
                    .filter_map(|turn| turn.files.iter().find(|file| file.path == path.path));
                let mut previous = undone.next();
                for next in undone {
                    if previous.is_some_and(|file| file.after != next.before) {
                        return true;
                    }
                    previous = Some(next);
                }
                if now == path.content {
                    return false;
                }
                let left = turns
                    .iter()
                    .rev()
                    .find_map(|turn| turn.files.iter().find(|file| file.path == path.path))
                    .map(|file| file.after.clone());
                left != Some(now)
                    || self.turns.iter().any(|turn| {
                        turn.id > base_turn
                            && turn.session_id != session_id
                            && turn.workspace == workspace
                            && turn.files.iter().any(|file| file.path == path.path)
                    })
            })
            .map(|path| path.path.clone())
            .collect()
    }

    pub(super) fn arm(
        &mut self,
        session_id: &str,
        workspace: &str,
        base_turn: u64,
        target_turn: Option<u64>,
        target_label: String,
        plan: RestorePlan,
    ) {
        let RestorePlan { paths, kept } = plan;
        let changed = self.drifted(session_id, workspace, base_turn, &paths);
        self.rewind = Some(PendingFileRewind {
            target_turn,
            session_id: session_id.to_owned(),
            workspace: PathBuf::from(workspace),
            target_label,
            paths,
            changed,
            kept,
            undo: false,
            requested: std::time::Instant::now(),
            base_turn,
        });
    }

    pub(super) fn plan_restore(
        &self,
        session_id: &str,
        workspace: &str,
        include_count: usize,
    ) -> Result<RestorePlan, String> {
        let turns = self.session_turns(session_id, workspace);
        let include = include_count.min(turns.len());
        // What the first undone turn found is the state to return to: it keeps work done by hand
        // since the last kept turn. A file no undone turn touched takes what the kept turns left.
        let mut desired: BTreeMap<String, (Option<String>, bool, bool)> = BTreeMap::new();
        for turn in turns.iter().skip(include) {
            for file in &turn.files {
                desired
                    .entry(file.path.clone())
                    .or_insert_with(|| (file.before.clone(), file.before_stored, file.executable));
            }
        }
        for turn in turns.iter().take(include).rev() {
            for file in &turn.files {
                desired
                    .entry(file.path.clone())
                    .or_insert_with(|| (file.after.clone(), file.after_stored, file.executable));
            }
        }
        let mut paths = Vec::new();
        let mut kept = Vec::new();
        for (path, (hash, stored, executable)) in desired {
            if hash.as_deref() == Some(UNSEEN) {
                kept.push(path);
                continue;
            }
            if hash.is_some() && !stored {
                return Err(lumen_i18n::tr_args(
                    "state.msg.snapshot_for_path_was_too_large_to_keep_cannot_restore_it",
                    &[(
                        "path",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&path)),
                    )],
                ));
            }
            let action = match &hash {
                Some(_) => FileAction::Modified,
                None => FileAction::Deleted,
            };
            paths.push(RewindPath {
                path,
                content: hash,
                action,
                executable,
            });
        }
        Ok(RestorePlan { paths, kept })
    }

    /// Arm a restore to how the files were at the end of turn `target_turn` (`/rewind files`).
    pub(crate) fn request_turn_rewind(
        &mut self,
        session_id: &str,
        target_turn: u64,
    ) -> Result<usize, String> {
        let Some(turn) = self
            .turns
            .iter()
            .find(|turn| turn.id == target_turn)
            .cloned()
        else {
            return Err(lumen_i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string());
        };
        if turn.session_id != session_id {
            return Err(
                lumen_i18n::tr("state.msg.that_checkpoint_belongs_to_another_session").to_string(),
            );
        }
        let turns = self.session_turns(session_id, &turn.workspace);
        let position = turns
            .iter()
            .position(|candidate| candidate.id == target_turn)
            .map(|pos| pos + 1)
            .unwrap_or(turns.len());
        let plan = self.plan_restore(session_id, &turn.workspace, position)?;
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_before_that_turn"));
        }
        let count = plan.paths.len();
        self.arm(
            session_id,
            &turn.workspace,
            target_turn,
            Some(target_turn),
            format!("turn #{target_turn}"),
            plan,
        );
        Ok(count)
    }

    pub(crate) fn request_message_rewind(
        &mut self,
        session_id: &str,
        message_index: usize,
    ) -> Result<usize, String> {
        let Some(workspace) = self
            .turns
            .iter()
            .filter(|turn| turn.session_id == session_id)
            .max_by_key(|turn| (turn.message_index, turn.id))
            .map(|turn| turn.workspace.clone())
        else {
            return Err(lumen_i18n::tr("state.msg.no_checkpoints_for_this_session").to_string());
        };
        let turns = self.session_turns(session_id, &workspace);
        let include = turns
            .iter()
            .take_while(|turn| turn.message_index < message_index)
            .count();
        if include == turns.len() {
            return Err(
                lumen_i18n::tr("state.msg.no_file_changes_in_the_rewound_turns").to_string(),
            );
        }
        let plan = self.plan_restore(session_id, &workspace, include)?;
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_in_the_rewound_turns"));
        }
        let count = plan.paths.len();
        let target_turn = turns.get(include).map(|turn| turn.id);
        let base_turn = target_turn.map_or(0, |id| id.saturating_sub(1));
        let label =
            lumen_i18n::tr_with("korean.msg.before_message", &[("a1", &(message_index + 1))]);
        self.arm(session_id, &workspace, base_turn, target_turn, label, plan);
        if let Some(rewind) = &mut self.rewind {
            rewind.undo = true;
        }
        Ok(count)
    }

    /// Arm a restore that takes back what turn `target_turn` and every later turn of the chat
    /// changed. Files only earlier turns touched, and files already as they were, are left out.
    pub(crate) fn request_turn_undo(
        &mut self,
        session_id: &str,
        target_turn: u64,
    ) -> Result<usize, String> {
        let Some(workspace) = self
            .turns
            .iter()
            .find(|turn| turn.id == target_turn && turn.session_id == session_id)
            .map(|turn| turn.workspace.clone())
        else {
            return Err(lumen_i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string());
        };
        let turns = self.session_turns(session_id, &workspace);
        let position = turns
            .iter()
            .position(|turn| turn.id == target_turn)
            .unwrap_or(turns.len());
        let touched: HashSet<String> = turns[position..]
            .iter()
            .flat_map(|turn| turn.files.iter().map(|file| file.path.clone()))
            .collect();
        let mut plan = self.plan_restore(session_id, &workspace, position)?;
        plan.kept.retain(|path| touched.contains(path));
        plan.paths.retain_mut(|path| {
            if !touched.contains(&path.path) {
                return false;
            }
            let Ok(target) = workspace_file(Path::new(&workspace), &path.path) else {
                return true; // refused by the restore itself
            };
            match crate::restore_guard::disk_hash(&target) {
                Ok(now) if now == path.content => false,
                Ok(None) => {
                    path.action = FileAction::Added;
                    true
                }
                _ => true,
            }
        });
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_before_that_turn"));
        }
        let count = plan.paths.len();
        self.arm(
            session_id,
            &workspace,
            target_turn.saturating_sub(1),
            Some(target_turn),
            format!("turn #{target_turn}"),
            plan,
        );
        if let Some(rewind) = &mut self.rewind {
            rewind.undo = true;
        }
        Ok(count)
    }

    pub(crate) fn request_back(&mut self, session_id: &str, back: usize) -> Result<usize, String> {
        let turn_id = self
            .turns
            .iter()
            .rev()
            .filter(|turn| turn.session_id == session_id)
            .nth(back.saturating_sub(1))
            .map(|turn| turn.id)
            .ok_or_else(|| lumen_i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string())?;
        self.request_turn_rewind(session_id, turn_id)
    }

    pub(crate) fn pending_rewind(&self) -> Option<&PendingFileRewind> {
        self.rewind.as_ref()
    }

    /// Forget a pending restore of `folder`: a turn is about to write there.
    pub(crate) fn drop_rewind_in(&mut self, folder: &Path) {
        if self
            .rewind
            .as_ref()
            .is_some_and(|rewind| crate::turn_machine::folders_overlap(&rewind.workspace, folder))
        {
            self.rewind = None;
        }
    }

    pub(crate) fn cancel_rewind(&mut self) -> bool {
        self.rewind.take().is_some()
    }

    /// Work that appeared after the request was shown needs its own confirmation: the restore
    /// is armed again with those files named.
    pub(crate) fn recheck_drift(
        &mut self,
        rewind: PendingFileRewind,
    ) -> Result<PendingFileRewind, String> {
        let now = self.drifted(
            &rewind.session_id,
            &rewind.workspace.to_string_lossy(),
            rewind.base_turn,
            &rewind.paths,
        );
        if now.iter().all(|path| rewind.changed.contains(path)) {
            return Ok(rewind);
        }
        let mut armed = rewind;
        armed.changed = now;
        let warning = crate::restore_guard::restore_warning(&armed).unwrap_or_default();
        self.rewind = Some(armed);
        Err(warning)
    }

    /// Apply the pending restore: the number of files and where their old contents were saved.
    pub(crate) fn confirm_rewind(&mut self) -> Result<(usize, Option<PathBuf>), String> {
        let Some(rewind) = self.rewind.take() else {
            return Err(
                lumen_i18n::tr("state.msg.no_file_restore_is_waiting_for_confirmation").to_string(),
            );
        };
        let canonical = lumen_common::paths::canonicalize(&rewind.workspace).map_err(|err| {
            lumen_i18n::tr_args(
                "state.msg.workspace_is_unavailable_err",
                &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
            )
        })?;
        if canonical.to_string_lossy() != rewind.workspace.to_string_lossy() {
            return Err(lumen_i18n::tr(
                "state.msg.workspace_moved_since_the_checkpoint_refusing_to_restore",
            )
            .to_string());
        }
        let mut targets: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(rewind.paths.len());
        for path in &rewind.paths {
            let target = workspace_file(&canonical, &path.path)?;
            let bytes = match &path.content {
                Some(hash) => Some(self.read_blob(hash)?),
                None => None,
            };
            targets.push((target, bytes));
        }
        let executable: Vec<bool> = rewind.paths.iter().map(|path| path.executable).collect();
        self.recheck_drift(rewind)?;
        let files: Vec<PathBuf> = targets.iter().map(|(target, _)| target.clone()).collect();
        let backup =
            crate::restore_guard::back_up(&self.dir().join(BACKUPS_DIR), &canonical, &files)
                .map_err(|err| {
                    lumen_i18n::tr_args(
                        "checkpoint.restore.backup_failed",
                        &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                    )
                })?;
        apply_restore(&targets)?;
        for ((target, bytes), path) in targets.iter().zip(&executable) {
            if *path && bytes.is_some() {
                lumen_core::fsutil::set_executable(target).map_err(|err| err.to_string())?;
            }
        }
        Ok((targets.len(), backup))
    }
}
