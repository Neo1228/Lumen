//! Scenes for the cards external agents raise: question, plan review, approval with an
//! "always allow" choice.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use lumen_provider::{AgentQuestion, ApprovalKind, QuestionOption};

use crate::State;
use crate::approvals::{ApprovalExtra, MAIN_TURN_OWNER, PendingApproval};
use crate::status::StatusMessage;

fn option(label: &str, description: &str) -> QuestionOption {
    QuestionOption {
        label: label.to_string(),
        description: description.to_string(),
        preview: None,
    }
}

impl State {
    fn scene_agent_request(&mut self, tool: &str, detail: &str, extra: ApprovalExtra) {
        self.scene_multi_agent();
        let gate = Arc::clone(&self.approval.gate);
        if let Ok(mut inner) = gate.inner.lock() {
            // Request ids start from a per-process random base; pin them so scene keys (which
            // embed the id) render the same every time.
            gate.next_id.store(0, Ordering::Relaxed);
            let id = gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            inner.extras.insert(id, extra);
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: tool.into(),
                preview: None,
                detail: detail.into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.thinking"));
    }

    /// An edit one of several running subagents asks about.
    pub(crate) fn scene_subagent_approval(&mut self) {
        let gate = Arc::clone(&self.approval.gate);
        if let Ok(mut inner) = gate.inner.lock() {
            gate.next_id.store(0, Ordering::Relaxed);
            let id = gate.next_id.fetch_add(1, Ordering::Relaxed) + 1;
            inner.extras.insert(
                id,
                ApprovalExtra {
                    kind: ApprovalKind::Tool,
                    always_label: None,
                    context: lumen_provider::ApprovalContext {
                        subagent: Some(lumen_provider::SubagentRef {
                            call: "b".into(),
                            label: "#2 worker: add a regression test for the reset".into(),
                        }),
                        ..Default::default()
                    },
                },
            );
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "edit".into(),
                preview: None,
                detail: "edit src/backoff_tests.rs".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
    }

    pub(crate) fn scene_agent_question(&mut self) {
        let questions = vec![
            AgentQuestion {
                id: "q0".into(),
                header: "Surface".into(),
                question: "Which surface should carry the review queue?".into(),
                options: vec![
                    option("Sidebar", "Always visible, narrow"),
                    option("Inspector", "Beside the diff, wider"),
                    option("Dialog", "Modal, interrupts work"),
                ],
                multi_select: false,
                allow_other: true,
                secret: false,
            },
            AgentQuestion {
                id: "q1".into(),
                header: "Checks".into(),
                question: "Which checks should run before it opens?".into(),
                options: vec![
                    option("Lint", "clippy and rustfmt"),
                    option("Tests", "unit and integration"),
                ],
                multi_select: true,
                allow_other: true,
                secret: false,
            },
        ];
        self.scene_agent_request(
            "ask_user",
            "Which surface should carry the review queue?",
            ApprovalExtra {
                kind: ApprovalKind::Questions(questions),
                always_label: None,
                context: Default::default(),
            },
        );
        let id = self
            .approval
            .gate
            .pending()
            .first()
            .map_or(0, |item| item.id);
        self.question_pick(id, 0, 1);
        self.question_go(id, 1);
    }

    pub(crate) fn scene_agent_plan(&mut self) {
        let markdown = "**Plan**\n\n1. Add a `greeting.txt` with \"hello\".\n2. Print it with `cat`.\n3. Run the formatter and the unit tests, then summarise what changed.";
        self.scene_agent_request(
            "plan",
            "Plan",
            ApprovalExtra {
                kind: ApprovalKind::PlanReview {
                    markdown: markdown.into(),
                },
                always_label: None,
                context: Default::default(),
            },
        );
    }

    /// A tool approval with the provider's description, reason and needed path.
    pub(crate) fn scene_agent_context(&mut self) {
        self.scene_agent_request(
            "Bash",
            "cargo test --offline --workspace",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some("Always allow cargo commands".into()),
                context: lumen_provider::ApprovalContext {
                    description: Some("Run the unit tests before opening the pull request".into()),
                    reason: Some("The command writes build output outside the workspace".into()),
                    blocked_path: Some("/var/cache/lumen/target/debug/deps".into()),
                    subagent: None,
                    withdrawn: None,
                },
            },
        );
    }

    /// A tool approval with words typed on its reply line.
    pub(crate) fn scene_agent_reply_typed(&mut self) {
        self.scene_agent_always();
        if let Some(id) = self.approval.gate.pending().first().map(|item| item.id) {
            self.set_approval_reply(id, "keep the file, just print its size");
        }
    }

    /// A plan review with words typed on its reply line.
    pub(crate) fn scene_agent_plan_typed(&mut self) {
        self.scene_agent_plan();
        if let Some(id) = self.approval.gate.pending().first().map(|item| item.id) {
            self.set_approval_reply(id, "make the new line say \"goodbye\"");
        }
    }

    pub(crate) fn scene_agent_always(&mut self) {
        self.scene_agent_request(
            "Bash",
            "cargo test --offline --workspace",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some("Always allow cargo commands".into()),
                context: Default::default(),
            },
        );
    }
}
