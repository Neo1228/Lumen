//! Which worktrees may be removed and why.

use super::*;

impl std::fmt::Debug for CleanupState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CleanupState")
            .field("candidates", &self.candidates.len())
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// `worktree/file` for every ignored file the ticked worktrees hold.
pub(crate) fn ignored_lines(candidates: &[Candidate]) -> Vec<String> {
    candidates
        .iter()
        .filter(|candidate| candidate.selected)
        .flat_map(|candidate| {
            let name = candidate.name();
            let unknown = candidate
                .evidence
                .ignored_unknown
                .then(|| lumen_i18n::tr("git.ignored.unknown"));
            let prefix = name.clone();
            unknown
                .map(|text| format!("{name}: {text}"))
                .into_iter()
                .chain(
                    candidate
                        .evidence
                        .ignored
                        .iter()
                        .map(move |file| format!("{prefix}/{file}")),
                )
        })
        .collect()
}

/// `3d ago`, `2h ago`, `just now`.
pub(crate) fn age_label(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    let (id, n) = match secs {
        0..=59 => return lumen_i18n::tr("time.just_now"),
        60..=3599 => ("time.compact.minutes", secs / 60),
        3600..=86_399 => ("time.compact.hours", secs / 3600),
        86_400..=2_591_999 => ("time.compact.days", secs / 86_400),
        2_592_000..=31_535_999 => ("time.compact.months", secs / 2_592_000),
        _ => ("time.compact.years", secs / 31_536_000),
    };
    lumen_i18n::tr_args(id, &[("n", lumen_i18n::Arg::Str(&n.to_string()))])
}

/// What the worktree holds that git ignores, if anything.
pub(crate) fn ignored_tag(evidence: &Evidence) -> Option<EvidenceTag> {
    let text = if evidence.ignored_unknown {
        lumen_i18n::tr("git.ignored.unknown")
    } else if evidence.ignored.is_empty() {
        return None;
    } else {
        lumen_i18n::tr_args(
            "git.ignored.tag",
            &[("n", lumen_i18n::Arg::Usize(evidence.ignored.len()))],
        )
    };
    Some(EvidenceTag {
        text,
        tone: EvidenceTone::Warn,
    })
}

pub(crate) fn tags_for(candidate: &Candidate, now: u64) -> Vec<EvidenceTag> {
    let evidence = &candidate.evidence;
    let tag = |text: String, tone| EvidenceTag { text, tone };
    let mut tags = Vec::new();
    if candidate.archived {
        tags.push(tag(
            lumen_i18n::tr("cleanup.tag.archived"),
            EvidenceTone::Neutral,
        ));
    } else if candidate.sleeping {
        tags.push(tag(
            lumen_i18n::tr("state.lane.sleeping"),
            EvidenceTone::Neutral,
        ));
    }
    // A seeded or older scan only knows `merged`: read it as a plain merge.
    let merge = if evidence.merged && evidence.merge == MergeKind::None {
        MergeKind::Ancestor
    } else {
        evidence.merge
    };
    match merge {
        MergeKind::None if evidence.no_commits => tags.push(tag(
            lumen_i18n::tr("cleanup.tag.no_commits"),
            EvidenceTone::Neutral,
        )),
        MergeKind::Ancestor => tags.push(tag(
            lumen_i18n::tr_args(
                "cleanup.tag.merged_into",
                &[("base", lumen_i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::Cherry => tags.push(tag(
            lumen_i18n::tr_args(
                "cleanup.tag.rebased_into",
                &[("base", lumen_i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::Squash => tags.push(tag(
            lumen_i18n::tr_args(
                "cleanup.tag.squashed_into",
                &[("base", lumen_i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::None => tags.push(tag(
            lumen_i18n::tr("cleanup.tag.not_merged"),
            EvidenceTone::Neutral,
        )),
    }
    if evidence.remote == RemoteBranch::Missing {
        // Gone from the remote after a merge is routine; gone with local-only commits is a risk.
        tags.push(tag(
            lumen_i18n::tr("cleanup.tag.no_remote"),
            if evidence.merged {
                EvidenceTone::Good
            } else {
                EvidenceTone::Warn
            },
        ));
    }
    if let Some(time) = evidence.last_commit
        && candidate.idle(now)
    {
        tags.push(tag(
            lumen_i18n::tr_args(
                "cleanup.tag.idle_days",
                &[(
                    "n",
                    lumen_i18n::Arg::Str(&(now.saturating_sub(time) / 86_400).to_string()),
                )],
            ),
            EvidenceTone::Neutral,
        ));
    }
    if evidence.dirty == 0 {
        tags.push(tag(lumen_i18n::tr("cleanup.tag.clean"), EvidenceTone::Good));
    } else {
        tags.push(tag(
            lumen_i18n::tr_args(
                "cleanup.tag.uncommitted",
                &[("n", lumen_i18n::Arg::Str(&evidence.dirty.to_string()))],
            ),
            EvidenceTone::Warn,
        ));
    }
    tags.extend(ignored_tag(evidence));
    match (evidence.ahead, evidence.behind) {
        (Some(ahead), behind) => {
            if ahead > 0 {
                tags.push(tag(
                    lumen_i18n::tr_args(
                        "cleanup.tag.unpushed",
                        &[("n", lumen_i18n::Arg::Str(&ahead.to_string()))],
                    ),
                    EvidenceTone::Warn,
                ));
            }
            if let Some(behind) = behind.filter(|n| *n > 0) {
                tags.push(tag(
                    lumen_i18n::tr_with("korean.git.behind", &[("n", &behind)]),
                    EvidenceTone::Neutral,
                ));
            }
        }
        (None, _) if !evidence.merged && evidence.remote != RemoteBranch::Missing => {
            tags.push(tag(
                lumen_i18n::tr_source("No upstream"),
                EvidenceTone::Warn,
            ));
        }
        (None, _) => {}
    }
    tags
}

impl State {
    /// Candidates from the current scan, keeping the choices already made.
    pub(super) fn build_cleanup_candidates(&self) -> Vec<Candidate> {
        let previous = &self.ws.nav.cleanup.candidates;
        let mut out = Vec::new();
        for repo in &self.ws.nav.list.repos {
            let repo_name = repo
                .root
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            for item in &repo.items {
                let path = &item.entry.path;
                if *path == repo.root || self.ws.cwd.starts_with(path) {
                    continue;
                }
                let key = path.to_string_lossy().into_owned();
                let in_use = self.workspace_in_use(path);
                let selected = previous
                    .iter()
                    .find(|old| old.path == *path)
                    .is_some_and(|old| old.selected);
                out.push(Candidate {
                    path: path.clone(),
                    root: repo.root.clone(),
                    repo: repo_name.clone(),
                    base: repo.base.clone(),
                    branch: item.entry.branch.clone(),
                    evidence: item.evidence.clone(),
                    locked: item.entry.locked || in_use,
                    in_use,
                    sleeping: self.ws.nav.list.prefs.sleeping.contains(&key),
                    archived: self.ws.nav.list.prefs.archived.contains(&key),
                    selected,
                });
            }
        }
        // Oldest activity first (likeliest abandoned); unknown ages last.
        out.sort_by(|a, b| {
            let age = |c: &Candidate| c.evidence.last_commit.unwrap_or(u64::MAX);
            age(a).cmp(&age(b)).then(a.path.cmp(&b.path))
        });
        out
    }

    /// Tick exactly the listed worktrees that are in `paths`; locked ones stay out.
    pub(crate) fn cleanup_select_paths(&mut self, paths: &std::collections::BTreeSet<String>) {
        for candidate in &mut self.ws.nav.cleanup.candidates {
            candidate.selected =
                !candidate.locked && paths.contains(candidate.path.to_string_lossy().as_ref());
        }
    }

    pub fn open_cleanup(&mut self) {
        self.ws.nav.cleanup = CleanupState::default();
        self.ws.nav.cleanup.candidates = self.build_cleanup_candidates();
        self.ws.nav.overlay = NavOverlay::Cleanup;
        self.request_workspace_scan();
    }

    /// A scan landed while the dialog may be open: refresh its rows.
    pub(crate) fn cleanup_refresh_candidates(&mut self) {
        self.prune_nav_marks();
        if self.ws.nav.overlay != NavOverlay::Cleanup
            || self.ws.nav.cleanup.phase != CleanupPhase::Pick
        {
            return;
        }
        self.ws.nav.cleanup.candidates = self.build_cleanup_candidates();
        self.ws.nav.cleanup.scanned_at = Some(lumen_core::timeutil::now_secs());
        let last = self.cleanup_listed().len().saturating_sub(1);
        self.ws.nav.cleanup.cursor = self.ws.nav.cleanup.cursor.min(last);
    }
}
