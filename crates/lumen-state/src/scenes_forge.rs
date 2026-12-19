//! Deterministic scenes of the forge pages (Tasks list, pull request page, Checks panel). Every
//! row is fixed data: nothing reads a forge CLI or the network.

use lumen_core::tabs::TabKind;
use lumen_integrations::forge::{CheckItem, CommentItem, ForgeTask, PrDetail, PrStatus, TaskKind};

use crate::State;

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
        source: source.to_owned(),
        kind,
        number: Some(number),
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

impl State {
    /// The Tasks page with issues and pull requests of several forges.
    pub(crate) fn scene_forge_tasks(&mut self) {
        self.open_forge_page(TabKind::Tasks);
        let tasks = &mut self.forge.tasks;
        tasks.github.items = vec![
            task(
                128,
                "github",
                TaskKind::PullRequest,
                "Add jitter to the retry backoff",
                "open",
                &["bug", "provider"],
                "mira",
            ),
            task(
                127,
                "github",
                TaskKind::Issue,
                "Event stream stops updating after the laptop sleeps",
                "open",
                &["bug"],
                "",
            ),
            task(
                121,
                "github",
                TaskKind::PullRequest,
                "Retry uploads after a dropped connection",
                "merged",
                &[],
                "jun",
            ),
        ];
        tasks.linear.items = vec![task(
            42,
            "linear",
            TaskKind::Issue,
            "Sidebar shows stale session titles",
            "open",
            &["ui"],
            "jun",
        )];
        tasks.jira.error = Some("not configured".to_owned());
        tasks.loaded_once = true;
        tasks.loading = false;
    }

    /// The pull request page: description, comments, checks and the merge row.
    pub(crate) fn scene_forge_pr(&mut self) {
        let detail = PrDetail {
            pr: PrStatus {
                number: 128,
                title: "Add jitter to the retry backoff".to_owned(),
                state: "open".to_owned(),
                url: "https://forge.invalid/github/128".to_owned(),
                head_ref: "feature/retry-backoff".to_owned(),
                base_ref: "main".to_owned(),
                mergeable: "mergeable".to_owned(),
                checks: "failing".to_owned(),
            },
            body: "Spread reconnect attempts so a flapping server is not retried at full speed.\n\nThe delay now adds a random jitter of up to a quarter of the step.".to_owned(),
            author: "mira".to_owned(),
            comments: vec![
                CommentItem {
                    author: "jun".to_owned(),
                    body: "Looks right. Can the jitter use a seeded generator so the tests stay deterministic?".to_owned(),
                    created_at: "2026-12-18T09:12:00Z".to_owned(),
                    url: String::new(),
                },
                CommentItem {
                    author: "mira".to_owned(),
                    body: "Done in the last commit.".to_owned(),
                    created_at: "2026-12-18T10:40:00Z".to_owned(),
                    url: String::new(),
                },
            ],
        };
        let pr = &mut self.forge.pr;
        pr.selector = "128".to_owned();
        pr.detail = Some(detail);
        pr.checks = scene_checks();
        pr.error = None;
        pr.checks_error = None;
        pr.loading = false;
        self.bench.show_in_primary(TabKind::PullRequest);
        self.sync_open_tabs();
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
}
