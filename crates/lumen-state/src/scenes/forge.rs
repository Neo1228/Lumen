//! Deterministic scenes of the forge pages (Tasks list, pull request page, Checks panel). Every
//! row is fixed data: nothing reads a forge CLI or the network.

use lumen_core::tabs::TabKind;
use lumen_integrations::forge::{
    CheckItem, CommentItem, ForgeTask, PrDetail, PrFile, PrStatus, ProjectOwnerType,
    ProjectSummary, ProjectTable, ProjectView, Reaction, ReviewThread, Reviewer, TaskKind,
    ThreadComment,
};

use crate::State;

/// The clock the scene's Updated column counts from: 2026-12-19 17:00:00 UTC.
const SCENE_NOW: u64 = 1_797_699_600;

/// An ISO-8601 timestamp `ago` seconds before [`SCENE_NOW`].
fn ago(seconds: u64) -> String {
    let at = SCENE_NOW - seconds;
    let days = (at / 86_400) as i64;
    let (year, month, day) = lumen_common::civil::civil_from_days(days);
    let rest = at % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn people(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn task(
    number: u64,
    source: &str,
    kind: TaskKind,
    title: &str,
    state: &str,
    labels: &[&str],
    assignee: &str,
) -> ForgeTask {
    let id = match source {
        "linear" => format!("LUM-{number}"),
        _ => format!("#{number}"),
    };
    ForgeTask {
        id,
        title: title.to_owned(),
        state: state.to_owned(),
        url: format!("https://forge.invalid/{source}/{number}"),
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        assignee: assignee.to_owned(),
        assignees: people(&[assignee])
            .into_iter()
            .filter(|a| !a.is_empty())
            .collect(),
        source: source.to_owned(),
        kind,
        number: Some(number),
        ..ForgeTask::default()
    }
}

/// A pull request row with the review, checks and merge columns filled.
#[allow(clippy::too_many_arguments, reason = "one fixed scene row")]
fn pull_request(
    number: u64,
    title: &str,
    state: &str,
    author: &str,
    labels: &[&str],
    reviewers: &[&str],
    checks: &str,
    merge_state: &str,
    updated: u64,
) -> ForgeTask {
    ForgeTask {
        author: author.to_owned(),
        reviewers: people(reviewers),
        checks: checks.to_owned(),
        merge_state: merge_state.to_owned(),
        mergeable: if merge_state == "DIRTY" {
            "CONFLICTING"
        } else {
            "MERGEABLE"
        }
        .to_owned(),
        updated_at: ago(updated),
        head_ref: format!("feature/pr-{number}"),
        ..task(
            number,
            "github",
            TaskKind::PullRequest,
            title,
            state,
            labels,
            "",
        )
    }
}

fn check(name: &str, status: &str, conclusion: &str) -> CheckItem {
    CheckItem {
        name: name.to_owned(),
        status: status.to_owned(),
        conclusion: conclusion.to_owned(),
        url: String::new(),
    }
}

fn scene_checks() -> Vec<CheckItem> {
    vec![
        check("build (ubuntu-latest)", "completed", "success"),
        check("build (macos-latest)", "completed", "success"),
        check("clippy", "completed", "success"),
        check("nextest", "in_progress", ""),
        check("cargo deny", "completed", "failure"),
        check("docs", "queued", ""),
    ]
}

/// The pull request of the pull request scenes.
fn scene_pr_detail() -> PrDetail {
    PrDetail {
        pr: PrStatus {
            number: 128,
            title: "Add jitter to the retry backoff".to_owned(),
            state: "open".to_owned(),
            url: "https://forge.invalid/github/128".to_owned(),
            head_ref: "feature/retry-backoff".to_owned(),
            base_ref: "main".to_owned(),
            mergeable: "mergeable".to_owned(),
            checks: "3 passed, 1 failed, 2 pending".to_owned(),
        },
        body: "Spread reconnect attempts so a flapping server is not retried at full speed.\n\nThe delay now adds a random jitter of up to a quarter of the step.".to_owned(),
        author: "mira".to_owned(),
        comments: vec![
            CommentItem {
                author: "jun".to_owned(),
                body: "Looks right. Can the jitter use a seeded generator so the tests stay deterministic?".to_owned(),
                created_at: "2026-12-18T09:12:00Z".to_owned(),
                url: "https://forge.invalid/github/128#c1".to_owned(),
                reactions: vec![Reaction { content: "THUMBS_UP".to_owned(), count: 2 }],
            },
            CommentItem {
                author: "mira".to_owned(),
                body: "Done in the last commit.".to_owned(),
                created_at: "2026-12-18T10:40:00Z".to_owned(),
                url: String::new(),
                ..CommentItem::default()
            },
        ],
        draft: false,
        merge_state: "BLOCKED".to_owned(),
        review_decision: "REVIEW_REQUIRED".to_owned(),
        auto_merge: None,
        reviewers: vec![
            Reviewer { name: "jun".to_owned(), state: "CHANGES_REQUESTED".to_owned() },
            Reviewer { name: "ana".to_owned(), state: "REQUESTED".to_owned() },
            Reviewer { name: "bo".to_owned(), state: "APPROVED".to_owned() },
        ],
        head_oid: "9b7d0e2".to_owned(),
        labels: vec!["enhancement".to_owned(), "reliability".to_owned()],
        assignees: vec!["mira".to_owned()],
    }
}

const SCENE_PATCH_BACKOFF: &str = "@@ -0,0 +1,9 @@\n+//! Backoff with jitter.\n+\n+pub fn delay(step: u32, jitter: u32) -> u64 {\n+    let base = 100u64 << step.min(6);\n+    base + u64::from(jitter) % (base / 4)\n+}\n+\n+#[cfg(test)]\n+mod tests {}\n";
const SCENE_PATCH_OPENAI: &str = "@@ -10,7 +10,8 @@ impl Client {\n     fn retry(&self, attempt: u32) -> Duration {\n-        Duration::from_millis(100 << attempt)\n+        let jitter = self.seed.next();\n+        Duration::from_millis(backoff::delay(attempt, jitter))\n     }\n \n     fn limit(&self) -> u32 {\n@@ -40,3 +41,3 @@ impl Client {\n         3\n-        // fixed\n+        // capped\n     }\n";

fn scene_pr_file(path: &str, old: &str, status: &str, add: u32, del: u32, patch: &str) -> PrFile {
    PrFile {
        path: path.to_owned(),
        old_path: old.to_owned(),
        status: status.to_owned(),
        additions: add,
        deletions: del,
        patch: patch.to_owned(),
    }
}

fn scene_thread(id: &str, path: &str, line: u32, resolved: bool, outdated: bool) -> ReviewThread {
    ReviewThread {
        id: id.to_owned(),
        path: path.to_owned(),
        line: Some(line),
        resolved,
        outdated,
        can_resolve: true,
        comments: vec![
            ThreadComment {
                id: format!("{id}-1"),
                author: "jun".to_owned(),
                body:
                    "Should the jitter come from a seeded source so the tests stay deterministic?"
                        .to_owned(),
                created_at: "2026-12-18T09:12:00Z".to_owned(),
                url: String::new(),
                reactions: vec![Reaction {
                    content: "EYES".to_owned(),
                    count: 1,
                }],
            },
            ThreadComment {
                id: format!("{id}-2"),
                author: "mira".to_owned(),
                body: "Yes, the client owns a seeded generator now.".to_owned(),
                created_at: "2026-12-18T10:40:00Z".to_owned(),
                url: String::new(),
                reactions: Vec::new(),
            },
        ],
    }
}

impl State {
    /// The Tasks page with issues and pull requests of several forges.
    pub(crate) fn scene_forge_tasks(&mut self) {
        self.open_forge_page(TabKind::Tasks);
        self.apply_task_defaults();
        let tasks = &mut self.forge.tasks;
        tasks.clock = Some(SCENE_NOW);
        tasks.github.items = vec![
            pull_request(
                128,
                "Add jitter to the retry backoff",
                "open",
                "mira",
                &["bug", "provider"],
                &["jun", "ana"],
                "5 passed",
                "CLEAN",
                2 * 3600,
            ),
            pull_request(
                131,
                "Cache tile layout between frames",
                "open",
                "ana",
                &["perf"],
                &["mira"],
                "2 passed, 1 failed",
                "BLOCKED",
                26 * 3600,
            ),
            ForgeTask {
                draft: true,
                ..pull_request(
                    134,
                    "Draft: split the settings store",
                    "open",
                    "jun",
                    &[],
                    &[],
                    "1 pending",
                    "DRAFT",
                    4 * 86_400,
                )
            },
            pull_request(
                121,
                "Retry uploads after a dropped connection",
                "merged",
                "jun",
                &[],
                &["mira"],
                "4 passed",
                "CLEAN",
                3 * 86_400,
            ),
            ForgeTask {
                author: "ana".to_owned(),
                updated_at: ago(5 * 3600),
                ..task(
                    127,
                    "github",
                    TaskKind::Issue,
                    "Event stream stops updating after the laptop sleeps",
                    "open",
                    &["bug"],
                    "mira",
                )
            },
        ];
        tasks.linear.items = vec![ForgeTask {
            author: "jun".to_owned(),
            updated_at: ago(86_400),
            ..task(
                42,
                "linear",
                TaskKind::Issue,
                "Sidebar shows stale session titles",
                "open",
                &["ui"],
                "jun",
            )
        }];
        tasks.jira.error = Some("not configured".to_owned());
        tasks.loaded_once = true;
        tasks.loading = false;
    }

    /// The pull request page: description, comments, checks and the merge row.
    pub(crate) fn scene_forge_pr(&mut self) {
        let detail = scene_pr_detail();
        let pr = &mut self.forge.pr;
        pr.selector = "128".to_owned();
        pr.detail = Some(detail);
        pr.checks = scene_checks();
        pr.error = None;
        pr.checks_error = None;
        pr.loading = false;
        self.show_tab(TabKind::PullRequest);
        self.sync_open_tabs();
    }

    /// The Files tab: three files with diffs, one viewed, review threads and the merge row.
    pub(crate) fn scene_forge_pr_files(&mut self) {
        self.scene_forge_pr();
        let base = "main";
        let files = vec![
            scene_pr_file(
                "crates/provider/src/backoff.rs",
                "",
                "added",
                9,
                0,
                SCENE_PATCH_BACKOFF,
            ),
            scene_pr_file(
                "crates/provider/src/openai.rs",
                "",
                "modified",
                3,
                2,
                SCENE_PATCH_OPENAI,
            ),
            scene_pr_file(
                "docs/retry-settings.md",
                "docs/retry.md",
                "renamed",
                0,
                0,
                "",
            ),
        ];
        let pr = &mut self.forge.pr;
        pr.threads = vec![
            scene_thread("T1", "crates/provider/src/openai.rs", 12, false, false),
            scene_thread("T2", "crates/provider/src/backoff.rs", 5, true, true),
        ];
        pr.threads_load = crate::PrLoad::Ready;
        pr.files.layout = crate::DiffLayout::Inline;
        pr.files.key = "scene#128".to_owned();
        pr.files.viewed.insert("docs/retry-settings.md".to_owned());
        pr.files.files = files
            .into_iter()
            .enumerate()
            .map(|(index, file)| {
                let expanded = index < 2;
                let diff = expanded.then(|| {
                    crate::PrDiff(crate::DiffView::from_patch(
                        &file.path,
                        None,
                        crate::DiffSource::Branch(base.to_owned()),
                        crate::DiffLayout::Inline,
                        file.patch.clone(),
                    ))
                });
                crate::PrFileView {
                    file,
                    diff,
                    expanded,
                }
            })
            .collect();
        pr.files.load = crate::PrLoad::Ready;
        pr.tab = crate::PrTab::Files;
    }

    /// Scroll the pull request page to `offset`, as far as it is not clamped by a wheel.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_forge_pr_scroll(&mut self, offset: f32) {
        self.forge.pr.scroll = offset;
    }

    /// The files tab of a pull request with `count` changed Rust files, all expanded.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_expanded_pr_files(&mut self, count: usize) {
        self.scene_forge_pr_files();
        let files = (0..count).map(|n| {
            let patch = format!(
                "@@ -1,3 +1,3 @@\n fn file_{n}() {{\n-    let old = {n};\n+    let new = {n};\n }}\n"
            );
            let file = scene_pr_file(&format!("src/file_{n}.rs"), "", "modified", 1, 1, &patch);
            let source = crate::DiffSource::Branch("main".to_owned());
            let diff = crate::DiffView::from_patch(
                &file.path,
                None,
                source,
                crate::DiffLayout::Inline,
                file.patch.clone(),
            );
            crate::PrFileView {
                file,
                diff: Some(crate::PrDiff(diff)),
                expanded: true,
            }
        });
        self.forge.pr.threads.clear();
        self.forge.pr.files.files = files.collect();
    }

    /// The right-sidebar Checks panel with one failing, one running and one queued check.
    pub(crate) fn scene_forge_checks(&mut self) {
        let checks = &mut self.forge.checks;
        checks.open = true;
        checks.selector = "128".to_owned();
        checks.items = scene_checks();
        checks.loading = false;
        checks.error = None;
    }

    /// The Checks panel when the forge CLI could not list the checks.
    pub(crate) fn scene_forge_checks_failed(&mut self) {
        let checks = &mut self.forge.checks;
        checks.items.clear();
        checks.error = Some("gh: HTTP 502 Bad Gateway (https://api.github.com/graphql)".to_owned());
    }

    /// The Projects tab when the project view could not be fetched.
    pub(crate) fn scene_forge_projects_failed(&mut self) {
        self.scene_forge_projects();
        self.forge.tasks.projects.table_error =
            Some("gh: your token is missing the read:project scope".to_owned());
    }

    /// The Projects table after a cell edit was rejected.
    pub(crate) fn scene_forge_projects_edit_failed(&mut self) {
        self.scene_forge_projects();
        let projects = &mut self.forge.tasks.projects;
        projects.table = Some(ProjectTable {
            title: "Lumen".to_owned(),
            view: ProjectView {
                name: "Backlog".to_owned(),
                layout: "TABLE_LAYOUT".to_owned(),
                ..ProjectView::default()
            },
            ..ProjectTable::default()
        });
        projects.mutation_error = Some(lumen_i18n::tr("forge.msg.number_required"));
    }

    fn scene_forge_projects(&mut self) {
        self.scene_forge_tasks();
        self.forge.tasks.projects_tab = true;
        let projects = &mut self.forge.tasks.projects;
        projects.loaded_once = true;
        projects.active = Some(ProjectSummary {
            id: "PVT_1".to_owned(),
            owner: "GitHub".to_owned(),
            owner_type: ProjectOwnerType::Organization,
            number: 4,
            title: "Lumen".to_owned(),
            url: "https://github.com/orgs/GitHub/projects/4".to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scene_timestamps_count_back_from_the_scene_clock() {
        assert_eq!(super::ago(0), "2026-12-19T17:00:00Z");
        assert_eq!(super::ago(86_400 + 3_661), "2026-12-18T15:58:59Z");
    }
}
