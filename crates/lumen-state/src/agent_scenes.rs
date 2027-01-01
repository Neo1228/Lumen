//! Scenes for the cards external agents raise: question, plan review, approval with an
//! "always allow" choice.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use lumen_common::sandbox::{Reach, Standing};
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
        let gate = Arc::clone(&self.chat.approval.gate);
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
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.thinking"));
    }

    /// An edit one of several running subagents asks about.
    pub(crate) fn scene_subagent_approval(&mut self) {
        let gate = Arc::clone(&self.chat.approval.gate);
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
            .chat
            .approval
            .gate
            .pending()
            .first()
            .map_or(0, |item| item.id);
        self.question_pick(id, 0, 1);
        self.question_go(id, 1);
    }

    pub(crate) fn scene_agent_plan(&mut self) {
        let markdown = "**Plan**\n\n1. Move the retry limit into `config.toml`.\n2. Read it in `src/retry.rs`.\n3. Run the formatter and the unit tests, then summarise what changed.";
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
                always_label: Some(lumen_i18n::tr(
                    "chat_agents.approval.always_command_session",
                )),
                context: lumen_provider::ApprovalContext {
                    description: Some("Run the unit tests before opening the pull request".into()),
                    reason: Some("The command writes build output outside the workspace".into()),
                    blocked_path: Some("/var/cache/lumen/target/debug/deps".into()),
                    ..Default::default()
                },
            },
        );
    }

    /// A command of Lumen Native, with what the command sandbox comes to for it.
    pub(crate) fn scene_agent_sandbox(&mut self, standing: Standing) {
        let network = matches!(
            standing,
            Standing::Confined {
                reach: Reach::Everything,
                ..
            }
        );
        self.scene_agent_request(
            "run_command",
            "run_command cargo fetch",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: None,
                context: lumen_provider::ApprovalContext {
                    network,
                    sandbox: Some(standing),
                    ..Default::default()
                },
            },
        );
    }

    /// A command that asks to leave the sandbox, where a gate hook has a reason of its own to ask.
    pub(crate) fn scene_agent_sandbox_leave(&mut self) {
        self.scene_agent_request(
            "run_command",
            "run_command cargo publish",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: None,
                context: lumen_provider::ApprovalContext {
                    explicit: true,
                    leaves: true,
                    reason: Some("publishing needs a second look".into()),
                    ..Default::default()
                },
            },
        );
    }

    /// A saved "always allow" that no longer applies, on the card that asks again.
    pub(crate) fn scene_approval_rule_stale(&mut self) {
        let reason = lumen_provider::approval_rules::stale_reason(&[
            lumen_workspace::command_binding::Change::File("scripts/build.sh".into()),
            lumen_workspace::command_binding::Change::Destination,
        ]);
        self.scene_agent_request(
            "run_command",
            "run_command sh scripts/build.sh --release",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some(lumen_i18n::tr("chat_agents.approval.always_command")),
                context: lumen_provider::ApprovalContext {
                    reason: Some(reason),
                    ..Default::default()
                },
            },
        );
    }

    /// A tool approval with words typed on its reply line.
    pub(crate) fn scene_agent_reply_typed(&mut self) {
        self.scene_agent_always();
        if let Some(id) = self
            .chat
            .approval
            .gate
            .pending()
            .first()
            .map(|item| item.id)
        {
            self.set_approval_reply(id, "leave the folder, list what is in it");
        }
    }

    /// A plan review with words typed on its reply line.
    pub(crate) fn scene_agent_plan_typed(&mut self) {
        self.scene_agent_plan();
        if let Some(id) = self
            .chat
            .approval
            .gate
            .pending()
            .first()
            .map(|item| item.id)
        {
            self.set_approval_reply(id, "add a comment above the limit");
        }
    }

    /// The masked field for a secret, with a value typed in it.
    pub(crate) fn scene_agent_secret(&mut self) {
        let reason = "The staging API needs a deploy token. I will run scripts/deploy.sh with it once and check the health endpoint.";
        self.scene_agent_request(
            "request_secret",
            "request_secret DEPLOY_TOKEN",
            ApprovalExtra {
                kind: ApprovalKind::Secret(lumen_provider::SecretAsk {
                    name: "DEPLOY_TOKEN".into(),
                    reason: reason.into(),
                    as_file: false,
                    slot: lumen_provider::SecretSlot::default(),
                }),
                always_label: None,
                context: Default::default(),
            },
        );
        if let Some(id) = self
            .chat
            .approval
            .gate
            .pending()
            .first()
            .map(|item| item.id)
        {
            self.secret_field_edit(id, "not-a-real-token-0000");
        }
    }

    /// A step only the user can do.
    pub(crate) fn scene_agent_step(&mut self) {
        let instructions = "Open the sign-in link your identity provider just sent you and approve the request on your phone. Then I will rerun the deploy check.";
        self.scene_agent_request(
            "wait_for_user",
            "wait_for_user",
            ApprovalExtra {
                kind: ApprovalKind::ManualStep {
                    instructions: instructions.into(),
                },
                always_label: None,
                context: Default::default(),
            },
        );
    }

    /// The command about to receive the secret just typed.
    pub(crate) fn scene_agent_secret_command(&mut self) {
        self.scene_agent_request(
            "run_command",
            "run_command sh scripts/deploy.sh --target staging",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: None,
                context: lumen_provider::ApprovalContext {
                    secrets: vec!["DEPLOY_TOKEN".into()],
                    ..Default::default()
                },
            },
        );
    }

    pub(crate) fn scene_agent_always(&mut self) {
        self.scene_agent_request(
            "Bash",
            "cargo test --offline --workspace",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some(lumen_i18n::tr(
                    "chat_agents.approval.always_command_session",
                )),
                context: Default::default(),
            },
        );
    }

    /// A routine command of the built-in agent inside the command sandbox, with the one choice
    /// that remembers it.
    pub(crate) fn scene_approval_routine(&mut self) {
        self.scene_agent_request(
            "run_command",
            "run_command cargo test --offline --workspace",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some(lumen_i18n::tr("chat_agents.approval.always_command")),
                context: lumen_provider::ApprovalContext {
                    reach: Some(lumen_provider::Reach::Workspace),
                    ..Default::default()
                },
            },
        );
    }

    /// A command that asks to run outside the sandbox: a person decides, every time.
    pub(crate) fn scene_approval_outside(&mut self) {
        self.scene_agent_request(
            "run_command",
            "run_command git push origin fix/reconnect",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: None,
                context: lumen_provider::ApprovalContext {
                    reason: Some(lumen_i18n::tr("chat_agents.sandbox.leave_ask")),
                    explicit: true,
                    reach: Some(lumen_provider::Reach::Open),
                    ..Default::default()
                },
            },
        );
    }

    /// A project script run by an agent whose commands Lumen neither confines nor checkpoints.
    pub(crate) fn scene_approval_unknown(&mut self) {
        self.scene_agent_request(
            "Bash",
            "./scripts/migrate.sh --apply",
            ApprovalExtra {
                kind: ApprovalKind::Tool,
                always_label: Some(lumen_i18n::tr(
                    "chat_agents.approval.always_command_session",
                )),
                context: Default::default(),
            },
        );
    }
}
