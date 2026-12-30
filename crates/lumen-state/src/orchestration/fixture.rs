//! The painted task graph behind the orchestration renders and tests, one function a task.

use lumen_orchestration::model::{
    Dispatch, DispatchKind, DispatchStatus, GateSpec, Message, MessageKind, RunMeta, Task,
};
use lumen_orchestration::model::{
    OrchestrationConfig, PermissionRequest, PermissionStatus, Run, RunState, TaskState,
};

use crate::{PageKind, State};

fn plan_task() -> Task {
    Task {
        id: "plan".to_owned(),
        title: "Inspect the changelog and open issues".to_owned(),
        prompt: "Read CHANGELOG.md and list candidate release notes.".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        gate_index: 0,
        max_retries: 1,
        timeout_secs: 1_800,
        state: TaskState::Passed,
        attempts: 1,
        worktree: "/work/lumen-orchestrate-a1b2c3-plan".to_owned(),
        branch: "lumen-orchestrate-a1b2c3-plan".to_owned(),
        summary: Some("Found 6 merged pull requests for this release.".to_owned()),
        error: None,
        gate_output: None,
        criteria: Vec::new(),
        dispatches: vec![Dispatch {
            id: "d-plan-1".to_owned(),
            task_id: "plan".to_owned(),
            kind: DispatchKind::Worker,
            agent: "claude".to_owned(),
            worktree: "/work/lumen-orchestrate-a1b2c3-plan".to_owned(),
            attempt: 1,
            status: DispatchStatus::Done,
            started_at: 1_700_000_010,
            finished_at: Some(1_700_000_120),
            exit_code: Some(0),
            pid: None,
            result: None,
            ..Default::default()
        }],
        order: 0,
        retried: false,
        ..Default::default()
    }
}

fn notes_task() -> Task {
    Task {
        id: "notes".to_owned(),
        title: "Draft release notes".to_owned(),
        prompt: "Write the 0.1.0 release notes from the merged PRs.".to_owned(),
        deps: vec!["plan".to_owned()],
        agent: String::new(),
        gates: vec![
            GateSpec::Tests {
                command: vec!["cargo".into(), "test".into()],
            },
            GateSpec::default_review(),
        ],
        gate_index: 1,
        max_retries: 2,
        timeout_secs: 1_800,
        state: TaskState::Review,
        attempts: 1,
        worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
        branch: "lumen-orchestrate-a1b2c3-notes".to_owned(),
        summary: Some("Drafted 12 bullets; tests pass.".to_owned()),
        error: None,
        gate_output: Some("test result: ok. 3762 passed".to_owned()),
        criteria: Vec::new(),
        dispatches: vec![
            Dispatch {
                id: "d-notes-1".to_owned(),
                task_id: "notes".to_owned(),
                kind: DispatchKind::Worker,
                agent: "claude".to_owned(),
                worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
                attempt: 1,
                status: DispatchStatus::Done,
                started_at: 1_700_000_200,
                finished_at: Some(1_700_000_310),
                exit_code: Some(0),
                pid: None,
                result: None,
                ..Default::default()
            },
            Dispatch {
                id: "d-notes-review".to_owned(),
                task_id: "notes".to_owned(),
                kind: DispatchKind::Reviewer,
                agent: "claude".to_owned(),
                worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
                attempt: 1,
                status: DispatchStatus::Running,
                started_at: 1_700_000_330,
                finished_at: None,
                exit_code: None,
                pid: None,
                result: None,
                ..Default::default()
            },
        ],
        order: 1,
        retried: false,
        ..Default::default()
    }
}

fn verify_task() -> Task {
    Task {
        id: "verify".to_owned(),
        title: "Run the regression gate".to_owned(),
        prompt: "Run scripts/regression_gate.sh and report failures.".to_owned(),
        deps: vec!["notes".to_owned()],
        agent: String::new(),
        gates: vec![GateSpec::Tests {
            command: vec!["cargo".to_owned(), "test".to_owned()],
        }],
        gate_index: 0,
        max_retries: 1,
        timeout_secs: 2_400,
        state: TaskState::Pending,
        attempts: 0,
        worktree: String::new(),
        branch: String::new(),
        summary: None,
        error: None,
        gate_output: None,
        criteria: Vec::new(),
        dispatches: Vec::new(),
        order: 2,
        retried: false,
        ..Default::default()
    }
}

fn docs_task() -> Task {
    Task {
        id: "docs".to_owned(),
        title: "Update the README screenshots".to_owned(),
        prompt: "Refresh the dashboard screenshot.".to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        gate_index: 0,
        max_retries: 0,
        timeout_secs: 1_200,
        state: TaskState::Failed,
        attempts: 1,
        worktree: "/work/lumen-orchestrate-a1b2c3-docs".to_owned(),
        branch: "lumen-orchestrate-a1b2c3-docs".to_owned(),
        summary: None,
        error: Some("worker exited 1: screenshot tool unavailable".to_owned()),
        gate_output: None,
        criteria: Vec::new(),
        dispatches: Vec::new(),
        order: 3,
        retried: false,
        ..Default::default()
    }
}

impl State {
    /// Build a deterministic task graph for scene renders and tests (no store reads).
    pub fn scene_orchestration_fixture(&mut self) {
        self.transcript.chat_extras.clock_pin = Some(1_700_000_600);
        let config = OrchestrationConfig::default();
        let meta = RunMeta {
            id: "r-7f3a".to_owned(),
            goal: "Ship the release notes and verify the build".to_owned(),
            repo: Some("/work/lumen".to_owned()),
            base_branch: Some("main".to_owned()),
            workspace: "/work/lumen".to_owned(),
            created_at: 1_700_000_000,
            depth: 0,
            config,
            ..Default::default()
        };

        let mut run = Run::new(meta);
        run.state = RunState::Running;
        run.updated_at = 1_700_000_600;
        run.tasks = vec![plan_task(), notes_task(), verify_task(), docs_task()];
        let message = Message {
            id: "m1".to_owned(),
            run_id: "r-7f3a".to_owned(),
            from: "notes".to_owned(),
            to: "coordinator".to_owned(),
            kind: MessageKind::Status,
            subject: "Draft ready for review".to_owned(),
            body: "Twelve bullets written; waiting on the reviewer.".to_owned(),
            task_id: Some("notes".to_owned()),
            created_at: 1_700_000_320,
            read: false,
            delivered: true,
            held: false,
            reply_to: None,
            key: None,
            repeat: false,
        };
        run.messages.push(message);
        run.permissions.push(PermissionRequest {
            id: "p1".to_owned(),
            run_id: "r-7f3a".to_owned(),
            task_id: "notes".to_owned(),
            action: "cargo fmt --all".to_owned(),
            reason: "The reviewer asked for formatted sources.".to_owned(),
            status: PermissionStatus::Pending,
            decided_by: None,
            decision_reason: String::new(),
            created_at: 1_700_000_340,
            decided_at: None,
        });
        self.fleet.orchestration.run = Some(run.clone());
        self.fleet.orchestration.runs = vec![lumen_orchestration::summarize(&run)];
        self.route_to_page(PageKind::Orchestration);
    }
}
