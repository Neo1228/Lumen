//! Scanning the folders that hold projects.

use super::*;

/// What a scan needs from the settings: which sources of worktrees to show and Lumen's own
/// worktree folder.
pub(crate) struct ScanRules {
    /// Where trust grants for repository settings are kept.
    pub(crate) data_dir: PathBuf,
    pub(crate) visibility: lumen_workspace::worktree_sources::Visibility,
    pub(crate) managed_base: Option<PathBuf>,
    /// The workspace the app is in: always shown, whatever its source says.
    pub(crate) current: PathBuf,
    /// Plain folders opened as projects (`ListPrefs::folders`).
    pub(crate) folders: std::collections::BTreeSet<String>,
}

/// A folder without git, listed as a project of one workspace.
pub(crate) fn folder_project(root: PathBuf, rules: &ScanRules) -> Option<ScanRepo> {
    if !rules.folders.contains(root.to_string_lossy().as_ref()) {
        return None;
    }
    let entry = WorktreeEntry {
        path: root.clone(),
        head: String::new(),
        branch: None,
        detached: false,
        bare: false,
        locked: false,
        prunable: false,
    };
    Some(ScanRepo {
        root,
        base: String::new(),
        items: vec![ScanItem {
            entry,
            evidence: Evidence::default(),
        }],
        hidden: Vec::new(),
        git: false,
        extras: Default::default(),
    })
}

pub(crate) fn scan(paths: &[PathBuf], rules: &ScanRules) -> Vec<ScanRepo> {
    let mut repos: Vec<ScanRepo> = Vec::new();
    for path in paths {
        if repos.len() >= MAX_REPOS {
            break;
        }
        let canonical = lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !canonical.is_dir()
            || repos
                .iter()
                .any(|repo| repo.items.iter().any(|item| item.entry.path == canonical))
        {
            continue;
        }
        let entries = worktree_scan::list(&canonical).unwrap_or_default();
        let Some(first) = entries.first() else {
            repos.extend(folder_project(canonical, rules));
            continue;
        };
        let root =
            lumen_common::paths::canonicalize(&first.path).unwrap_or_else(|_| first.path.clone());
        if repos.iter().any(|repo| repo.root == root) {
            continue;
        }
        let base = worktree_scan::default_base(&root);
        let (entries, hidden): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .filter(|entry| !entry.bare)
            .partition(|entry| {
                let path = lumen_common::paths::canonicalize(&entry.path)
                    .unwrap_or_else(|_| entry.path.clone());
                if path == rules.current {
                    return true;
                }
                let origin = rules
                    .visibility
                    .origin(&root, &path, rules.managed_base.as_deref());
                rules.visibility.shows(&origin)
            });
        // Past the cap the main checkout and the workspace the app is in stay; the rest keep
        // git's order.
        let mut entries: Vec<WorktreeEntry> = entries
            .into_iter()
            .map(|mut entry| {
                entry.path = lumen_common::paths::canonicalize(&entry.path).unwrap_or(entry.path);
                entry
            })
            .collect();
        if entries.len() > MAX_ITEMS_PER_REPO
            && let Some(at) = entries.iter().position(|entry| entry.path == rules.current)
            && at >= MAX_ITEMS_PER_REPO
        {
            let current = entries.remove(at);
            entries.insert(1.min(entries.len()), current);
        }
        entries.truncate(MAX_ITEMS_PER_REPO);
        let items = read_evidence(entries, &base);
        let extras = repo_extras(&root, &base, &items, &rules.data_dir);
        repos.push(ScanRepo {
            root,
            base,
            items,
            git: true,
            extras,
            hidden: hidden.into_iter().take(MAX_ITEMS_PER_REPO).collect(),
        });
    }
    repos
}

/// Sort key of a mark: waiting first, then working, failed and done.
pub(crate) fn mark_rank(state: AgentMarkState) -> u8 {
    match state {
        AgentMarkState::Waiting => 0,
        AgentMarkState::Working => 1,
        AgentMarkState::Failed => 2,
        AgentMarkState::Done => 3,
    }
}

/// Read the evidence of every worktree in `entries` on a few threads at once: each one costs
/// several git processes, and a long list would otherwise stretch one rescan.
pub(crate) fn read_evidence(entries: Vec<WorktreeEntry>, base: &str) -> Vec<ScanItem> {
    let read = |entry: &WorktreeEntry| {
        if entry.prunable || !entry.path.is_dir() {
            Evidence::default()
        } else {
            worktree_scan::evidence(&entry.path, base)
        }
    };
    let mut evidence: Vec<Evidence> = Vec::with_capacity(entries.len());
    let chunk = entries.len().div_ceil(EVIDENCE_THREADS).max(1);
    std::thread::scope(|scope| {
        // Every worker is spawned before the first join.
        let mut handles = Vec::with_capacity(EVIDENCE_THREADS);
        handles.extend(
            entries
                .chunks(chunk)
                .map(|part| scope.spawn(move || part.iter().map(read).collect::<Vec<_>>())),
        );
        for (handle, part) in handles.into_iter().zip(entries.chunks(chunk)) {
            match handle.join() {
                Ok(found) => evidence.extend(found),
                Err(_) => evidence.extend(part.iter().map(|_| Evidence::default())),
            }
        }
    });
    entries
        .into_iter()
        .zip(evidence)
        .map(|(entry, evidence)| ScanItem { entry, evidence })
        .collect()
}

/// The run script and file overlaps of one repository, read on the scan thread.
pub(crate) fn repo_extras(
    root: &Path,
    base: &str,
    items: &[ScanItem],
    data_dir: &Path,
) -> RepoExtras {
    let paths: Vec<PathBuf> = items
        .iter()
        .filter(|item| !item.entry.prunable && item.entry.path.is_dir())
        .map(|item| item.entry.path.clone())
        .collect();
    RepoExtras {
        runnable: lumen_workspace::repo_config::load_trusted(data_dir, root)
            .is_some_and(|settings| !settings.run_script.is_empty()),
        overlaps: if paths.len() > 1 {
            worktree_overlap::overlaps(&paths, base)
        } else {
            Default::default()
        },
    }
}

pub(crate) fn dir_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether Settings hides `repo` from the sidebar. The saved key is the checkout the switch was
/// flipped in, which may be a linked worktree of the repository.
pub(crate) fn repo_hidden(hidden: &[String], repo: &ScanRepo) -> bool {
    hidden.iter().any(|key| {
        let key = Path::new(key);
        repo.root == key || repo.items.iter().any(|item| item.entry.path == key)
    })
}

impl State {
    /// Roots of the repositories the workspace scan found (main checkouts).
    pub(crate) fn scanned_repo_roots(&self) -> Vec<PathBuf> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.clone())
            .collect()
    }

    /// Ask for a rescan at the next tick (a workspace changed, was created or removed).
    pub(crate) fn request_workspace_scan(&mut self) {
        self.ws.nav.list.refresh = true;
    }

    /// Worktrees the Settings sources hid in the last scan, with their repository roots.
    pub(crate) fn hidden_worktree_entries(&self) -> Vec<(PathBuf, WorktreeEntry)> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| {
                repo.hidden
                    .iter()
                    .map(move |entry| (repo.root.clone(), entry.clone()))
            })
            .collect()
    }

    /// Paths a scan starts from: the workspace, recent workspaces, project members and the
    /// repositories already known.
    pub(crate) fn scan_start_paths(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.ws.cwd.clone()];
        // Repositories the list already shows come before recents, so a long recent list
        // cannot push a listed project out of the scan.
        paths.extend(self.ws.nav.list.repos.iter().map(|repo| repo.root.clone()));
        for project in &self.ws.projects.projects {
            paths.extend(
                project
                    .members
                    .iter()
                    .map(|member| PathBuf::from(&member.path)),
            );
        }
        paths.extend(self.ws.nav.list.prefs.folders.iter().map(PathBuf::from));
        paths.extend(self.ws.recent_workspaces.iter().map(PathBuf::from));
        let mut seen = std::collections::HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths.truncate(MAX_START_PATHS);
        paths
    }

    pub(crate) fn poll_workspace_list(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = self.ws.nav.list.job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.list.job = Some(job),
                JobPoll::Done(mut repos) => {
                    if self.drop_removed_projects(&mut repos) {
                        self.save_nav_prefs();
                    }
                    self.ws.nav.list.repos = repos;
                    self.attention.forget_canonical_paths();
                    changed = true;
                    self.nav_list_rescanned();
                }
                JobPoll::Lost => {}
            }
        }
        let due = self.ws.nav.list.refresh
            || self
                .ws
                .nav
                .list
                .last
                .is_none_or(|at| at.elapsed() >= SCAN_INTERVAL);
        if self.ws.nav.live && self.ws.nav.list.job.is_none() && due {
            let paths = self.scan_start_paths();
            self.ws.nav.list.refresh = false;
            self.ws.nav.list.last = Some(Instant::now());
            let rules = ScanRules {
                visibility: self.worktree_visibility(),
                managed_base: self.managed_base(),
                current: lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone()),
                folders: self.ws.nav.list.prefs.folders.clone(),
                data_dir: self.host.data_dir.clone(),
            };
            self.ws.nav.list.job = Some(Job::spawn(lumen_i18n::inherit(move || {
                scan(&paths, &rules)
            })));
        }
        changed
    }

    /// A scan landed: put what depends on it (the cleanup candidates) in step.
    pub(crate) fn nav_list_rescanned(&mut self) {
        self.cleanup_refresh_candidates();
    }

    /// Whether any project is listed, whatever the current view or search hides.
    pub fn has_projects(&self) -> bool {
        !self.ws.nav.list.repos.is_empty()
    }
}
