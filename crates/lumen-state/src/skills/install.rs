use super::*;

/// Wall-clock limit for `git clone` of a skill source.
pub(super) const SKILL_CLONE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Wall-clock limit for `git ls-remote` of a skill source.
pub(super) const SKILL_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Skill sources probed at once.
pub(super) const SKILL_PROBE_WORKERS: usize = 3;

/// Run `git` with prompts off and a deadline; stdout on success, stderr text on failure.
pub(super) fn skills_git(
    args: &[&std::ffi::OsStr],
    timeout: std::time::Duration,
) -> Result<Vec<u8>, String> {
    use lumen_common::proc::{CaptureLimits, WaitOutcome, capture};
    // Blocking: workers call this (update check and update tasks); the synchronous `State`
    // methods that reach it are used by tests and scene seeding only.
    let mut child = lumen_common::proc::git_command()
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| lumen_i18n::tr_with("korean.msg.could_not_run_git", &[("err", &err)]))?;
    let captured = capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: 64 * 1024,
            grace: std::time::Duration::from_secs(1),
            timeout_grace: std::time::Duration::from_millis(200),
        },
    );
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => Ok(captured.stdout),
        WaitOutcome::Exited(_) => {
            let message = String::from_utf8_lossy(&captured.stderr).trim().to_owned();
            Err(if message.is_empty() {
                lumen_i18n::tr("korean.msg.git_failed")
            } else {
                message
            })
        }
        WaitOutcome::TimedOut => Err(lumen_i18n::tr("korean.msg.git_timed_out")),
        WaitOutcome::Failed(err) => Err(lumen_i18n::tr_with(
            "korean.msg.git_failed_2",
            &[("err", &err)],
        )),
    }
}

/// Shallow-clone `source` into `dest`; the cloned commit.
pub(super) fn skills_git_clone(source: &str, dest: &Path) -> Result<String, String> {
    use std::ffi::OsStr;
    let _ = fs::remove_dir_all(dest);
    skills_git(
        &[
            OsStr::new("clone"),
            OsStr::new("--depth"),
            OsStr::new("1"),
            OsStr::new("--quiet"),
            OsStr::new("--"),
            OsStr::new(source),
            dest.as_os_str(),
        ],
        SKILL_CLONE_TIMEOUT,
    )?;
    let head = skills_git(
        &[
            OsStr::new("-C"),
            dest.as_os_str(),
            OsStr::new("rev-parse"),
            OsStr::new("HEAD"),
        ],
        SKILL_PROBE_TIMEOUT,
    );
    Ok(head
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
        .unwrap_or_default())
}

/// What a source fetch produced: the directory holding the skill, the commit of a git source and
/// the staging directory to delete afterwards.
pub(super) struct SkillFetch {
    pub(super) origin: PathBuf,
    pub(super) commit: String,
    pub(super) staging: Option<PathBuf>,
}

/// Fetch `source` (clone a git URL into `staging`, or point at a local path).
pub(super) fn skills_fetch_update(source: &str, staging: &Path) -> Option<SkillFetch> {
    if skills_is_git_source(source) {
        let commit = skills_git_clone(source, staging).ok()?;
        Some(SkillFetch {
            origin: staging.to_path_buf(),
            commit,
            staging: Some(staging.to_path_buf()),
        })
    } else {
        Some(SkillFetch {
            origin: PathBuf::from(source),
            commit: String::new(),
            staging: None,
        })
    }
}

/// Latest commit (git source) or content fingerprint (local path) of an installed skill's source.
pub(super) fn skills_probe_latest(item: &InstalledSkill) -> Option<String> {
    if skills_is_git_source(&item.source) {
        use std::ffi::OsStr;
        let out = skills_git(
            &[
                OsStr::new("ls-remote"),
                OsStr::new("--"),
                OsStr::new(&item.source),
                OsStr::new("HEAD"),
            ],
            SKILL_PROBE_TIMEOUT,
        )
        .ok()?;
        String::from_utf8_lossy(&out)
            .split_whitespace()
            .next()
            .map(str::to_owned)
    } else {
        find_skill_dir(Path::new(&item.source)).map(|dir| skill_fingerprint(&dir.join("SKILL.md")))
    }
}

/// Probe every installed skill, [`SKILL_PROBE_WORKERS`] at a time.
pub(super) fn skills_probe_all(installed: Vec<InstalledSkill>) -> Vec<(String, Option<String>)> {
    let queue = std::sync::Mutex::new(installed.iter().enumerate());
    let results = std::sync::Mutex::new(Vec::with_capacity(installed.len()));
    std::thread::scope(|scope| {
        for _ in 0..SKILL_PROBE_WORKERS.min(installed.len()) {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().ok().and_then(|mut it| it.next());
                    let Some((index, item)) = next else { break };
                    let latest = skills_probe_latest(item);
                    if let Ok(mut out) = results.lock() {
                        out.push((index, item.key.clone(), latest));
                    }
                }
            });
        }
    });
    let mut out = results.into_inner().unwrap_or_default();
    out.sort_by_key(|(index, ..)| *index);
    out.into_iter()
        .map(|(_, key, latest)| (key, latest))
        .collect()
}

/// Metadata recorded when a skill was installed from a path or git URL.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct InstalledSkill {
    /// Absolute SKILL.md (or command file) path of the installed copy.
    pub key: String,
    /// Original source: a filesystem path or a git URL.
    pub source: String,
    /// Commit hash for a git source, empty for a local path.
    #[serde(default)]
    pub commit: String,
    /// Content fingerprint of the source at install time.
    #[serde(default)]
    pub hash: String,
    /// Unix seconds of the last successful check.
    #[serde(default)]
    pub checked_unix: u64,
}

pub(super) fn skills_is_git_source(source: &str) -> bool {
    source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("ssh://")
        || source.starts_with("file://")
        || source.starts_with("git@")
        || source.ends_with(".git")
}

pub(super) fn find_skill_dir(root: &Path) -> Option<PathBuf> {
    if root.is_file() {
        return (root.file_name().is_some_and(|n| n == "SKILL.md")).then(|| {
            root.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| root.to_path_buf())
        });
    }
    if !root.is_dir() {
        return None;
    }
    if root.join("SKILL.md").is_file() {
        return Some(root.to_path_buf());
    }
    let mut dirs = sorted_children(root);
    dirs.sort();
    dirs.into_iter()
        .find(|child| child.is_dir() && child.join("SKILL.md").is_file())
}

pub(super) fn skill_fingerprint(file: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let bytes = fs::read(file).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

pub(super) fn unique_install_destination(base: &Path, name: &str) -> (String, PathBuf) {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("skill");
    }
    for index in 1..=9999usize {
        let candidate = if index == 1 {
            slug.clone()
        } else {
            format!("{slug}-{index}")
        };
        let path = base.join(&candidate);
        if !path.exists() {
            return (candidate, path);
        }
    }
    (slug.clone(), base.join(slug))
}

/// Replace the folder `dest` with a copy of `src`. The new copy is complete before the old folder
/// moves, so a failure leaves the installed skill as it was. The old folder is copied to `backup`
/// when one is given.
pub(super) fn replace_skill_dir(
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
) -> Result<(), String> {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let next = dest.with_file_name(format!(".{name}.update"));
    let old = dest.with_file_name(format!(".{name}.previous"));
    let _ = fs::remove_dir_all(&next);
    let _ = fs::remove_dir_all(&old);
    let result = (|| {
        fs::create_dir_all(&next).map_err(|err| err.to_string())?;
        copy_skill_dir(src, &next)?;
        if dest.exists() {
            if let Some(backup) = backup {
                fs::create_dir_all(backup).map_err(|err| err.to_string())?;
                copy_skill_dir(dest, backup)?;
            }
            fs::rename(dest, &old).map_err(|err| err.to_string())?;
        }
        fs::rename(&next, dest).map_err(|err| {
            let _ = fs::rename(&old, dest);
            err.to_string()
        })
    })();
    let _ = fs::remove_dir_all(&next);
    if dest.exists() {
        let _ = fs::remove_dir_all(&old);
    }
    result
}

pub(super) fn copy_skill_dir(src: &Path, dst: &Path) -> Result<(), String> {
    fn walk(src: &Path, dst: &Path, copied: &mut usize, depth: usize) -> Result<(), String> {
        if *copied >= 200 || depth > 12 {
            return Ok(());
        }
        let entries = fs::read_dir(src).map_err(|err| {
            lumen_i18n::tr_with("korean.msg.could_not_read_source", &[("err", &err)])
        })?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == ".git" {
                continue;
            }
            let from = entry.path();
            let to = dst.join(&name);
            let meta = fs::symlink_metadata(&from).map_err(|err| {
                lumen_i18n::tr_with(
                    "korean.msg.could_not_stat",
                    &[("from", &from.display()), ("err", &err)],
                )
            })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                fs::create_dir_all(&to).map_err(|err| {
                    lumen_i18n::tr_with(
                        "korean.msg.could_not_create_2",
                        &[("to", &to.display()), ("err", &err)],
                    )
                })?;
                walk(&from, &to, copied, depth + 1)?;
            } else if meta.is_file() {
                fs::copy(&from, &to).map_err(|err| {
                    lumen_i18n::tr_with(
                        "korean.msg.could_not_copy",
                        &[("from", &from.display()), ("err", &err)],
                    )
                })?;
                *copied += 1;
            }
        }
        Ok(())
    }
    let mut copied = 0usize;
    walk(src, dst, &mut copied, 0)
}

impl State {
    /// Open the install dialog.
    pub fn skills_install_open(&mut self) {
        self.pages.skills.install_open = true;
        self.pages.skills.install_source.set_text("");
        self.pages.skills.share_path = None;
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
        self.pages.skills.fetching = None;
    }

    pub fn skills_install_is_open(&self) -> bool {
        self.pages.skills.install_open
    }

    pub fn skills_install_close(&mut self) {
        self.pages.skills.install_open = false;
        self.pages.skills.import_preview = None;
        self.pages.skills.import_error = None;
        self.pages.skills.fetching = None;
    }

    pub fn skills_install_field(&self) -> &lumen_core::textfield::TextField {
        &self.pages.skills.install_source
    }

    pub fn skills_install_field_mut(&mut self) -> &mut lumen_core::textfield::TextField {
        &mut self.pages.skills.install_source
    }

    pub fn skills_install_set_source(&mut self, source: &str) {
        let field = &mut self.pages.skills.install_source;
        field.set_text(source);
        field.move_doc_end(false);
    }

    pub fn skills_install_source(&self) -> String {
        self.pages.skills.install_source.text().to_owned()
    }

    /// Submit the install dialog: fetch a trust preview first; the preview dialog's trust
    /// action performs the actual install (never clones/copies straight from the URL field).
    pub fn skills_install_submit(&mut self) {
        if self.pages.skills.import_preview.is_some() {
            self.skills_import_trust();
            return;
        }
        let source = self.pages.skills.install_source.text().trim().to_owned();
        if source.is_empty() {
            self.pages.skills.import_error =
                Some(lumen_i18n::tr("korean.msg.enter_a_source_path_or_git_url"));
            return;
        }
        self.skills_import_preview_task();
    }

    /// Install a skill from a local path or git URL into the workspace `.lumen/skills` root.
    /// Blocks: tests and scene seeding only; the dialog previews on a worker.
    pub fn skills_install_from(&mut self, source: &str) -> Result<PathBuf, String> {
        self.skills_ensure_disabled();
        let source = source.trim();
        if source.is_empty() {
            return Err(lumen_i18n::tr("korean.msg.enter_a_source_path_or_git_url"));
        }
        let git_source = skills_is_git_source(source);
        let mut staging: Option<PathBuf> = None;
        let (origin_dir, commit) = if git_source {
            let staging_dir = self.host.data_dir.join(format!(
                "skills-staging-{}",
                lumen_core::timeutil::now_secs()
            ));
            let _ = fs::remove_dir_all(&staging_dir);
            let commit = skills_git_clone(source, &staging_dir)?;
            staging = Some(staging_dir.clone());
            (staging_dir, commit)
        } else {
            let path = PathBuf::from(source);
            if !path.exists() {
                return Err(lumen_i18n::tr_with(
                    "korean.msg.source_does_not_exist",
                    &[("source", &source)],
                ));
            }
            (path, String::new())
        };
        let Some(skill_dir) = find_skill_dir(&origin_dir) else {
            if let Some(staging) = &staging {
                let _ = fs::remove_dir_all(staging);
            }
            return Err(lumen_i18n::tr("korean.msg.no_skill_md_found_in_the_source"));
        };
        let skill_file = skill_dir.join("SKILL.md");
        let meta_text = fs::read_to_string(&skill_file).unwrap_or_default();
        let (front, _) = split_frontmatter(&meta_text);
        let name = frontmatter_value(&front, "name")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| {
                skill_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "skill".to_owned())
            });
        let hash = skill_fingerprint(&skill_dir.join("SKILL.md"));
        let base = self
            .ws
            .cwd
            .join(lumen_core::paths::LUMEN_DIR)
            .join("skills");
        let (slug, dest) = unique_install_destination(&base, &name);
        let _ = slug;
        if let Err(err) = fs::create_dir_all(&dest) {
            if let Some(staging) = &staging {
                let _ = fs::remove_dir_all(staging);
            }
            return Err(lumen_i18n::tr_with(
                "korean.msg.could_not_create",
                &[("dest", &dest.display()), ("err", &err)],
            ));
        }
        let copy_result = copy_skill_dir(&skill_dir, &dest);
        if let Some(staging) = &staging {
            let _ = fs::remove_dir_all(staging);
        }
        copy_result?;
        // A new install: an approval left by a skill removed from this folder does not apply.
        let _ = self.content_pins().forget(&content_pins::skill_key(&dest));
        let target = dest.join("SKILL.md");
        let key = target.to_string_lossy().into_owned();
        let entry = InstalledSkill {
            key: key.clone(),
            source: source.to_owned(),
            commit,
            hash,
            checked_unix: lumen_core::timeutil::now_secs(),
        };
        self.pages.skills.installed.retain(|item| item.key != key);
        self.pages.skills.installed.push(entry);
        self.pages
            .skills
            .freshness
            .insert(key, SkillFreshness::UpToDate);
        self.skills_save_disabled();
        self.skills_refresh();
        self.save();
        Ok(target)
    }

    /// Check every installed skill against its source. Local paths compare content; git sources
    /// ask `git ls-remote` for the current HEAD. Blocks on the network: the window uses
    /// [`State::skills_check_updates_task`].
    pub fn skills_check_updates(&mut self) -> usize {
        self.skills_ensure_disabled();
        let installed = self.pages.skills.installed.clone();
        let results = installed
            .iter()
            .map(|item| (item.key.clone(), skills_probe_latest(item)))
            .collect();
        self.skills_apply_check(results)
    }

    /// [`State::skills_check_updates`] off the UI thread: sources are probed on workers (three at
    /// a time) and the result lands on a later tick.
    pub fn skills_check_updates_task(&mut self) {
        self.skills_ensure_disabled();
        let installed = self.pages.skills.installed.clone();
        if installed.is_empty() {
            self.skills_apply_check(Vec::new());
            return;
        }
        self.spawn_task(
            "skills",
            move || skills_probe_all(installed),
            |state, results| {
                state.skills_apply_check(results);
            },
        );
    }

    /// Record probe results (`key`, latest commit or fingerprint) and report the count.
    pub(super) fn skills_apply_check(&mut self, results: Vec<(String, Option<String>)>) -> usize {
        let mut updates = 0usize;
        let now = lumen_core::timeutil::now_secs();
        for (key, latest) in results {
            let Some(item) = self
                .pages
                .skills
                .installed
                .iter_mut()
                .find(|known| known.key == key)
            else {
                continue;
            };
            let git = skills_is_git_source(&item.source);
            let changed = latest.as_deref().is_some_and(|value| {
                if git {
                    !value.is_empty() && value != item.commit
                } else {
                    value != item.hash
                }
            });
            item.checked_unix = now;
            let fresh = if changed {
                updates += 1;
                SkillFreshness::UpdateAvailable
            } else {
                SkillFreshness::UpToDate
            };
            self.pages.skills.freshness.insert(key, fresh);
        }
        self.skills_save_disabled();
        for entry in &mut self.pages.skills.entries {
            let key = entry.path.to_string_lossy().into_owned();
            if let Some(fresh) = self.pages.skills.freshness.get(&key) {
                entry.freshness = *fresh;
            }
        }
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "a11y_i18n.plural.state.msg.skill_updates_found_n",
            &[("n", lumen_i18n::Arg::Usize(updates))],
        ));
        updates
    }

    #[cfg(test)]
    pub fn skills_freshness_for(&self, path: &str) -> SkillFreshness {
        self.pages
            .skills
            .freshness
            .get(path)
            .copied()
            .unwrap_or(SkillFreshness::Local)
    }

    #[cfg(test)]
    pub fn skills_is_installed(&self, path: &str) -> bool {
        self.pages
            .skills
            .installed
            .iter()
            .any(|item| item.key == path)
    }

    /// Reinstall an installed skill from its recorded source, replacing the local copy. Blocks on
    /// the network for a git source: the window uses [`State::skills_update_path_task`].
    pub fn skills_update_path(&mut self, path: &str) -> bool {
        self.skills_ensure_disabled();
        let Some(meta) = self.skills_installed_meta(path) else {
            return false;
        };
        let fetched = skills_fetch_update(&meta.source, &self.skills_update_staging());
        self.skills_finish_update(path, meta, fetched)
    }

    /// [`State::skills_update_path`] with the clone on a worker thread.
    pub fn skills_update_path_task(&mut self, path: &str) -> bool {
        self.skills_ensure_disabled();
        let Some(meta) = self.skills_installed_meta(path) else {
            return false;
        };
        let staging = self.skills_update_staging();
        let source = meta.source.clone();
        let path = path.to_owned();
        self.spawn_task(
            "skills",
            move || skills_fetch_update(&source, &staging),
            move |state, fetched| {
                state.skills_finish_update(&path, meta, fetched);
            },
        );
        true
    }

    pub(super) fn skills_installed_meta(&self, path: &str) -> Option<InstalledSkill> {
        self.pages
            .skills
            .installed
            .iter()
            .find(|item| item.key == path)
            .cloned()
    }

    pub(super) fn skills_update_staging(&self) -> PathBuf {
        self.host.data_dir.join(format!(
            "skills-update-{}",
            lumen_core::timeutil::now_secs()
        ))
    }

    /// Copy a fetched source over the installed skill and record it.
    pub(super) fn skills_finish_update(
        &mut self,
        path: &str,
        meta: InstalledSkill,
        fetched: Option<SkillFetch>,
    ) -> bool {
        let Some(fetch) = fetched else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.skill_update_failed"));
            return false;
        };
        let staging = fetch.staging.clone();
        let cleanup = || {
            if let Some(staging) = &staging {
                let _ = fs::remove_dir_all(staging);
            }
        };
        let Some(skill_dir) = find_skill_dir(&fetch.origin) else {
            cleanup();
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.skill_update_failed"));
            return false;
        };
        let Some(dest) = Path::new(path).parent().map(Path::to_path_buf) else {
            cleanup();
            return false;
        };
        // A SKILL.md that no longer matches what was installed was edited here: keep that copy.
        let edited =
            !meta.hash.is_empty() && skill_fingerprint(&dest.join("SKILL.md")) != meta.hash;
        let backup = edited.then(|| {
            let name = dest.file_name().unwrap_or_default().to_string_lossy();
            self.host
                .data_dir
                .join("skill-backups")
                .join(format!("{name}-{}", lumen_core::timeutil::now_secs()))
        });
        // Approve what is installed now if it was never seen, so the new contents are compared.
        let pin_key = content_pins::skill_key(&dest);
        if let Some(installed) = Snapshot::of_dir(&dest) {
            let _ = self.content_pins().check(pin_key.clone(), installed, &dest);
        }
        let copied = replace_skill_dir(&skill_dir, &dest, backup.as_deref());
        let commit = if fetch.staging.is_some() {
            fetch.commit
        } else {
            meta.commit
        };
        let hash = skill_fingerprint(&dest.join("SKILL.md"));
        cleanup();
        if copied.is_err() {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.skill_update_failed"));
            return false;
        }
        if let Some(existing) = self
            .pages
            .skills
            .installed
            .iter_mut()
            .find(|item| item.key == path)
        {
            existing.commit = commit;
            existing.hash = hash;
            existing.checked_unix = lumen_core::timeutil::now_secs();
        }
        self.pages
            .skills
            .freshness
            .insert(path.to_owned(), SkillFreshness::UpToDate);
        self.skills_save_disabled();
        self.skills_refresh();
        let held = Snapshot::of_dir(&dest)
            .is_none_or(|now| self.content_pins().check(pin_key, now, &dest).held());
        self.status = StatusMessage::success(match &backup {
            Some(kept) => lumen_i18n::tr_with(
                "state_fix.skill.updated_backup",
                &[("path", &kept.display())],
            ),
            None if held => lumen_i18n::tr("sidebar_home.pins.updated_review"),
            None => lumen_i18n::tr("state.msg.skill_updated"),
        });
        self.save();
        true
    }
}
