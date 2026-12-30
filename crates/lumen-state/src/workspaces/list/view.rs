//! The grouped list the sidebar draws.

use super::*;

impl State {
    /// The list as drawn: filtered by view and search, sorted, grouped.
    pub fn workspace_list_view(&self) -> WorkspaceListView {
        let prefs = &self.ws.nav.list.prefs;
        let query = self.chats.search.trim().to_lowercase();
        let active = self.active_worktree();
        let context = self.row_context();
        let mut sleeping = 0usize;
        let mut archived = 0usize;
        let mut groups: Vec<WorkspaceGroupView> = Vec::new();
        let mut all_rows: Vec<WorkspaceRowView> = Vec::new();
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        for repo in &self.ws.nav.list.repos {
            if repo_hidden(hidden, repo) {
                continue;
            }
            let mut rows: Vec<WorkspaceRowView> = Vec::new();
            for item in &repo.items {
                let row = self.row_view(repo, item, active, &context);
                if row.archived {
                    archived += 1;
                } else if row.sleeping {
                    sleeping += 1;
                }
                let shown = match prefs.view {
                    ViewFilter::Active => !row.archived,
                    ViewFilter::Sleeping => row.sleeping && !row.archived,
                    ViewFilter::Archived => row.archived,
                };
                // The workspace the app is in is never hidden: the list must show where you are.
                if !(shown || row.active && prefs.view == ViewFilter::Active) {
                    continue;
                }
                if !query.is_empty()
                    && !row.name.to_lowercase().contains(&query)
                    && !row.branch.to_lowercase().contains(&query)
                    && !repo_name(repo).to_lowercase().contains(&query)
                {
                    continue;
                }
                rows.push(row);
            }
            sort_rows(&mut rows, prefs.sort, &prefs.order);
            if prefs.hide_children {
                rows.retain(|row| row.depth == 0 || row.active);
            }
            if rows.is_empty() {
                continue;
            }
            all_rows.extend(rows.iter().cloned());
            let root = repo.root.to_string_lossy().into_owned();
            let collapsed = prefs.group_by == GroupBy::Repo && prefs.collapsed.contains(&root);
            let total = rows.len();
            groups.push(WorkspaceGroupView {
                name: repo_name(repo),
                collapsed,
                total,
                rows: if collapsed { Vec::new() } else { rows },
                root,
            });
        }
        let active_root = self
            .active_worktree()
            .and_then(|path| {
                self.ws
                    .nav
                    .list
                    .repos
                    .iter()
                    .find(|repo| path.starts_with(&repo.root))
                    .map(|repo| repo.root.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        if prefs.project_order.is_empty() {
            groups.sort_by(|a, b| {
                (b.root == active_root)
                    .cmp(&(a.root == active_root))
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        } else {
            let rank = |root: &str| {
                prefs
                    .project_order
                    .iter()
                    .position(|stored| stored == root)
                    .unwrap_or(usize::MAX)
            };
            groups.sort_by(|a, b| {
                rank(&a.root)
                    .cmp(&rank(&b.root))
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        groups = match prefs.group_by {
            GroupBy::Repo => groups,
            GroupBy::None => flatten(groups, prefs.sort, &prefs.order),
            GroupBy::Status | GroupBy::Pr => {
                group_rows(all_rows, prefs.group_by, prefs.sort, prefs)
            }
        };
        let total = groups.iter().map(|group| group.total).sum();
        WorkspaceListView {
            groups,
            group_by: prefs.group_by,
            sort: prefs.sort,
            view: prefs.view,
            sleeping,
            archived,
            total,
            scanning: self.ws.nav.list.scanning(),
        }
    }

    /// Section height budget for a sidebar column of `height` px.
    pub(crate) fn workspace_budget(height: f32) -> f32 {
        if height < 480.0 {
            // A short window keeps the Sessions header on screen: one group and one row.
            WORKSPACE_ROW_H + WORKSPACE_GROUP_H
        } else if height < 720.0 {
            WORKSPACE_ROW_H * 2.0 + WORKSPACE_GROUP_H
        } else if height < 820.0 {
            WORKSPACE_ROW_H * 3.0 + WORKSPACE_GROUP_H * 2.0
        } else {
            WORKSPACE_ROW_H * 5.0 + WORKSPACE_GROUP_H * 3.0
        }
    }

    /// The workspace section for a sidebar `height` px tall; `None` until a repository is known.
    pub fn workspace_section(&self, height: f32) -> Option<WorkspaceSection> {
        if !self.has_workspace_list() {
            return None;
        }
        let view = self.workspace_list_view();
        if self.sidebar_section_collapsed(SidebarSection::Projects) {
            return Some(WorkspaceSection {
                view,
                lines: Vec::new(),
                hidden: 0,
                above: 0,
                filter_row: false,
                height: WORKSPACE_HEADER_H,
            });
        }
        let budget = Self::workspace_budget(height).min(self.workspace_room(height));
        let grouped = view.group_by != GroupBy::None;
        let header_items = usize::from(grouped);
        let total_items: usize = view
            .groups
            .iter()
            .map(|group| header_items + group.rows.len())
            .sum();
        // The list scrolls by items (a group header or a row); a group scrolled partway keeps
        // its header on screen.
        let scroll = self.ws.nav.list.scroll.min(total_items.saturating_sub(1));
        let mut lines = Vec::new();
        let mut used = 0.0_f32;
        let mut hidden = 0usize;
        let mut above = 0usize;
        let mut consumed = 0usize;
        for (gi, group) in view.groups.iter().enumerate() {
            let group_items = header_items + group.rows.len();
            if consumed + group_items <= scroll {
                consumed += group_items;
                above += group.rows.len();
                continue;
            }
            let skip_rows = scroll.saturating_sub(consumed).saturating_sub(header_items);
            consumed += group_items;
            above += skip_rows;
            let header = if grouped { WORKSPACE_GROUP_H } else { 0.0 };
            // A header with no room for even its first row is left out with its rows.
            let first = group.rows.get(skip_rows).map_or(0.0, row_height);
            if used + header + first > budget && !lines.is_empty() {
                hidden += group.total.saturating_sub(skip_rows);
                continue;
            }
            if grouped {
                lines.push(WorkspaceLine::Group(gi));
                used += header;
            }
            for (ri, row) in group.rows.iter().enumerate().skip(skip_rows) {
                let row_h = row_height(row);
                if used + row_h > budget && lines.len() > usize::from(grouped) {
                    hidden += 1;
                    continue;
                }
                lines.push(WorkspaceLine::Row(gi, ri));
                used += row_h;
            }
        }
        self.ws.nav.list.last_hidden.set(hidden);
        self.ws.nav.list.last_visible.set(lines.len());
        let note = hidden > 0 || above > 0 || view.total == 0;
        let filter_row = false;
        let mut section_height = WORKSPACE_HEADER_H
            + lines
                .iter()
                .map(|line| match *line {
                    WorkspaceLine::Group(_) => WORKSPACE_GROUP_H,
                    WorkspaceLine::Row(gi, ri) => view
                        .groups
                        .get(gi)
                        .and_then(|group| group.rows.get(ri))
                        .map_or(WORKSPACE_ROW_H, row_height),
                })
                .sum::<f32>();
        if note {
            section_height += WORKSPACE_NOTE_H;
        }
        if filter_row {
            section_height += WORKSPACE_NOTE_H;
        }
        Some(WorkspaceSection {
            view,
            lines,
            hidden,
            above,
            filter_row,
            height: section_height,
        })
    }

    /// Scenes: a fixed set of repositories and worktrees (no git involved). The workspace the
    /// app is in becomes the main checkout of the first repository.
    #[expect(
        clippy::too_many_lines,
        reason = "a fixed scene table reads best as one literal list"
    )]
    pub(crate) fn seed_scene_list(&mut self) {
        let now = lumen_core::timeutil::now_secs();
        let root = self.ws.cwd.clone();
        let item = |path: PathBuf,
                    branch: &str,
                    dirty: usize,
                    ahead: Option<usize>,
                    behind: Option<usize>,
                    merged: bool,
                    age: u64| {
            ScanItem {
                entry: WorktreeEntry {
                    path,
                    branch: Some(branch.to_owned()),
                    ..WorktreeEntry::default()
                },
                evidence: Evidence {
                    dirty,
                    ahead,
                    behind,
                    merged,
                    last_commit: Some(now.saturating_sub(age)),
                    ..Evidence::default()
                },
            }
        };
        let sibling = |name: &str| {
            let base = root
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            root.parent()
                .unwrap_or(&root)
                .join(format!("{base}-{name}"))
        };
        let atlas = PathBuf::from("/work/atlas");
        let repos = vec![
            ScanRepo {
                root: root.clone(),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git: true,
                extras: Default::default(),
                items: vec![
                    item(root.clone(), "main", 0, Some(0), Some(0), true, 3_600),
                    item(
                        sibling("feature-login"),
                        "wt/feature-login",
                        3,
                        Some(2),
                        Some(0),
                        false,
                        2_400,
                    ),
                    item(
                        sibling("fix-sidebar"),
                        "wt/fix-sidebar",
                        0,
                        Some(1),
                        Some(0),
                        false,
                        1_800,
                    ),
                    item(
                        sibling("review-pr-42"),
                        "wt/review-pr-42",
                        0,
                        Some(0),
                        Some(1),
                        true,
                        172_800,
                    ),
                    item(
                        sibling("old-experiment"),
                        "wt/old-experiment",
                        1,
                        None,
                        None,
                        false,
                        2_592_000,
                    ),
                    item(
                        sibling("docs-pass"),
                        "wt/docs-pass",
                        0,
                        Some(0),
                        Some(0),
                        true,
                        300,
                    ),
                ],
            },
            ScanRepo {
                root: atlas.clone(),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git: true,
                extras: Default::default(),
                items: vec![
                    item(atlas.clone(), "main", 0, Some(0), Some(0), true, 90_000),
                    item(
                        atlas.with_file_name("atlas-metrics"),
                        "wt/metrics",
                        1,
                        Some(0),
                        Some(0),
                        false,
                        14_400,
                    ),
                ],
            },
        ];
        // One worktree sleeps and one has a checkpoint status, so the scene shows both.
        let sleeping = sibling("old-experiment").to_string_lossy().into_owned();
        self.ws.nav.list.prefs.sleeping.insert(sleeping);
        let status_key = sibling("feature-login").to_string_lossy().into_owned();
        let meta = self.ws.workspace_meta.entry(status_key).or_default();
        meta.status = "in-progress".to_owned();
        meta.comment = lumen_i18n::tr("state.scene.checkpoint_comment");
        let working = sibling("fix-sidebar");
        let running: Vec<u32> = self
            .fleet
            .agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .map(|run| run.id)
            .collect();
        for id in running {
            self.fleet.bind_folder(id, working.clone());
        }
        // Marks no headless run can produce: other providers and CLIs, a failed run, and work
        // that finished unseen (the card turns bold).
        let mark = |glyph: &str, state, count| AgentMark {
            glyph: glyph.to_owned(),
            state,
            count,
        };
        let path_text = |path: &Path| path.to_string_lossy().into_owned();
        let now_secs = lumen_core::timeutil::now_secs();
        self.ws.nav.list.scene_marks.insert(
            path_text(&root),
            vec![mark("anthropic", AgentMarkState::Working, 1)],
        );
        self.ws.nav.list.scene_marks.insert(
            path_text(&sibling("review-pr-42")),
            vec![mark("openai", AgentMarkState::Done, 1)],
        );
        self.ws.nav.list.scene_marks.insert(
            path_text(&atlas.with_file_name("atlas-metrics")),
            vec![mark("gemini", AgentMarkState::Failed, 1)],
        );
        self.ws.nav.list.unread.insert(
            path_text(&sibling("feature-login")),
            UnreadMark {
                glyph: "anthropic".to_owned(),
                at: now_secs.saturating_sub(2_400),
            },
        );
        self.ws.nav.list.repos = repos;
        let pr = |number, title: &str, state: &str, head_ref: &str, checks: &str| {
            lumen_integrations::forge::PrStatus {
                number,
                title: title.to_owned(),
                state: state.to_owned(),
                url: format!("https://lumen.test/pull/{number}"),
                head_ref: head_ref.to_owned(),
                base_ref: "main".into(),
                mergeable: "MERGEABLE".into(),
                checks: checks.to_owned(),
            }
        };
        self.ws.nav.pr.seed(
            &root,
            &[
                pr(42, "Login redirect", "OPEN", "wt/feature-login", "passing"),
                pr(43, "Sidebar width", "DRAFT", "wt/fix-sidebar", "none"),
                pr(44, "Docs pass", "MERGED", "wt/docs-pass", "3 passed"),
            ],
        );
        self.ws.nav.pr.seed(
            &atlas,
            &[pr(
                45,
                "Metrics",
                "CLOSED",
                "wt/metrics",
                "1 failed, 1 pending",
            )],
        );
    }

    /// Every awake worktree path from the last sidebar scan (archived and sleeping skipped).
    pub(crate) fn awake_workspace_paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        for repo in self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|r| !repo_hidden(hidden, r))
        {
            for item in &repo.items {
                let path = item.entry.path.to_string_lossy().into_owned();
                if self.ws.nav.list.prefs.archived.contains(&path)
                    || self.ws.nav.list.prefs.sleeping.contains(&path)
                {
                    continue;
                }
                out.push(path);
            }
        }
        out
    }

    /// True once any repository was found: the sidebar draws the section only then.
    pub fn has_workspace_list(&self) -> bool {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| !repo.items.is_empty())
    }
}

#[cfg(test)]
mod timing {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use lumen_provider::ApprovalRequest;

    use super::*;

    #[test]
    #[ignore = "timing run, not a check"]
    fn workspace_list_view_time() {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-list", "timing");
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        let mut run = crate::turn_machine::Run::new(
            None,
            Arc::new(AtomicBool::new(false)),
            state.ws.cwd.clone(),
            usize::MAX,
        );
        run.id = state.chat.turn.next_id();
        let session = state.active_session_id();
        let _ = state.chat.turn.begin(&session, run);
        let owner = state.turn_owner();
        for _ in 0..4 {
            let hook = state.approval_hook(owner).expect("hook");
            std::thread::spawn(move || hook(ApprovalRequest::tool("run_command", "cargo test")));
        }
        lumen_common::testutil::wait_for("cards", || state.pending_approvals().len() == 4);

        let repos: Vec<ScanRepo> = (0..8)
            .map(|r| {
                let root = data.join(format!("repo{r}"));
                let items = (0..25)
                    .map(|w| {
                        let path = root.join(format!("tree{w}"));
                        std::fs::create_dir_all(&path).expect("tree");
                        ScanItem {
                            entry: WorktreeEntry {
                                path,
                                head: String::new(),
                                branch: Some(format!("wt/{w}")),
                                detached: false,
                                bare: false,
                                locked: false,
                                prunable: false,
                            },
                            evidence: Evidence::default(),
                        }
                    })
                    .collect();
                ScanRepo {
                    root,
                    base: "main".to_owned(),
                    items,
                    hidden: Vec::new(),
                    git: true,
                    extras: Default::default(),
                }
            })
            .collect();
        for n in 0..10 {
            let muted = data.join(format!("muted{n}"));
            std::fs::create_dir_all(&muted).expect("muted");
            state.attention.mute(muted.to_string_lossy().into_owned());
        }
        state.ws.nav.list.repos = repos;

        let row = data.join("repo0/tree0");
        let started = Instant::now();
        for _ in 0..200 {
            assert!(!state.is_workspace_muted(std::hint::black_box(&row)));
        }
        println!(
            "LATENCY is_workspace_muted: {:.3} us per row, 10 muted entries",
            started.elapsed().as_secs_f64() * 5_000.0
        );
        let started = Instant::now();
        for _ in 0..20 {
            assert_eq!(state.workspace_list_view().total, 200);
        }
        println!(
            "LATENCY workspace_list_view: {:.3} ms, 200 rows, 4 approvals, 10 muted",
            started.elapsed().as_secs_f64() * 50.0
        );
    }
}
