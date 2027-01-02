//! Chat, composer popups, approvals and context scenes.

use super::*;

/// A 40x24 PNG picture for the lightbox scene (generated stripes, no external files).
const LIGHTBOX_PNG: &str = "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";

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("chat-find", |state| {
        state.open_chat_find();
        state.handle_key(lumen_input::KeyInput::Text("stream".into()));
    }),
    ("slash-popup", |state| state.scene_slash_popup()),
    ("slash-popup-long", |state| state.scene_slash_popup_long()),
    ("light-slash-popup-long", |state| {
        state.set_theme(false);
        state.scene_slash_popup_long();
    }),
    ("slash-popup-mcp", |state| state.scene_slash_popup_mcp()),
    ("slash-popup-ko", |state| state.scene_slash_popup_ko()),
    ("light-slash-popup-ko", |state| {
        state.set_theme(false);
        state.scene_slash_popup_ko();
    }),
    ("slash-popup-few", |state| state.scene_slash_popup_few()),
    ("mention-popup-long", |state| {
        state.scene_mention_popup_long()
    }),
    ("light-mention-popup-long", |state| {
        state.set_theme(false);
        state.scene_mention_popup_long();
    }),
    ("mention-popup-ko", |state| state.scene_mention_popup_ko()),
    ("approval", |state| state.scene_approval()),
    ("approval-full", |state| state.scene_approval_full()),
    ("approval-binary", |state| {
        state.scene_approval_unseen(false)
    }),
    ("approval-oversize", |state| {
        state.scene_approval_unseen(true)
    }),
    ("approval-large", |state| state.scene_approval_large(false)),
    ("approval-large-read", |state| {
        state.scene_approval_large(true);
    }),
    ("attention-long", |state| state.scene_attention_long()),
    ("attention", |state| state.scene_attention()),
    ("light-attention", |state| {
        state.set_theme(false);
        state.scene_attention();
    }),
    ("context", |state| state.scene_context_menu()),
    ("context-panel", |state| state.scene_context_panel()),
    ("chat-working", |state| state.scene_chat_working()),
    ("light-context", |state| {
        state.set_theme(false);
        state.scene_context_menu();
    }),
    ("light-approval", |state| {
        state.set_theme(false);
        state.scene_approval();
    }),
    ("chat-empty", |state| state.scene_chat_empty()),
    ("chat-rich", |state| state.scene_chat_rich()),
    ("chat-md", |state| state.scene_chat_md()),
    ("ko-chat-text", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_korean();
    }),
    ("chat-rollup", |state| state.scene_chat_rollup()),
    ("chat-busy", |state| state.scene_chat_busy()),
    ("chat-model-popover", |state| {
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Models);
    }),
    ("chat-model-popover-fast", |state| {
        state.scene_chat_empty();
        state.scene_agent_options(false);
        state.set_picker(crate::PickerKind::Models);
    }),
    ("light-chat-model-popover-loading", |state| {
        state.set_theme(false);
        state.scene_chat_empty();
        state.scene_agent_options(true);
        state.set_picker(crate::PickerKind::Models);
    }),
    ("light-chat-model-popover", |state| {
        state.set_theme(false);
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Models);
    }),
    ("chat-mode-popover", |state| {
        state.scene_chat_empty();
        state.set_picker(crate::PickerKind::Modes);
    }),
    ("chat-mode-custom", |state| {
        state.scene_chat_empty();
        state.set_approval_mode(crate::ApprovalMode::Deny);
        state.select_mode(lumen_provider::HarnessMode::Plan);
        state.set_picker(crate::PickerKind::Modes);
    }),
    ("ko-chat-mode-custom", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_empty();
        state.set_approval_mode(crate::ApprovalMode::Auto);
        state.select_mode(lumen_provider::HarnessMode::Full);
        state.set_picker(crate::PickerKind::Modes);
    }),
    ("chat-chips", |state| {
        state.scene_chat_empty();
        state.set_plan_mode(true);
        state.set_goal("Ship the retry fix");
    }),
    ("chat-busy-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_chat_busy();
    }),
    ("chat-approval-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_full();
    }),
    ("chat-busy-light", |state| {
        state.set_theme(false);
        state.scene_chat_busy();
    }),
    ("onboarding-approval", |state| {
        state.scene_onboarding_step(OnboardingStep::Approval);
    }),
    ("onboarding-approval-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::Approval);
    }),
    ("prompt-outline", |state| state.scene_prompt_outline()),
    ("ko-prompt-outline", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_prompt_outline();
    }),
    ("chat-lightbox", |state| state.scene_chat_lightbox()),
    ("approval-rule-stale", |state| {
        state.scene_approval_rule_stale();
    }),
    ("ko-approval-rule-stale", |state| {
        state.set_language(crate::Lang::Ko);
        state.set_theme(true);
        state.scene_approval_rule_stale();
    }),
    ("approval-delete", |state| state.scene_approval_delete()),
    ("dark-approval-delete", |state| {
        state.set_theme(true);
        state.scene_approval_delete();
    }),
    ("ko-approval-delete", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_delete();
    }),
    ("approval-routine", |state| state.scene_approval_routine()),
    ("dark-approval-routine", |state| {
        state.set_theme(true);
        state.scene_approval_routine();
    }),
    ("ko-approval-routine", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_routine();
    }),
    ("approval-outside", |state| state.scene_approval_outside()),
    ("dark-approval-outside", |state| {
        state.set_theme(true);
        state.scene_approval_outside();
    }),
    ("ko-approval-outside", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_outside();
    }),
    ("approval-unknown", |state| state.scene_approval_unknown()),
    ("dark-approval-unknown", |state| {
        state.set_theme(true);
        state.scene_approval_unknown();
    }),
    ("ko-approval-unknown", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_unknown();
    }),
    ("dark-approval-diff", |state| {
        state.set_theme(true);
        state.scene_approval_diff();
    }),
    ("ko-approval-diff", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_approval_diff();
    }),
    ("approval-parts", |state| {
        state.scene_approval_diff();
        if let Some(card) = state.pending_approvals().first() {
            state.toggle_approval_parts(card.id);
        }
    }),
    ("turn-stalled", |state| state.scene_turn_stalled()),
    ("dark-turn-stalled", |state| {
        state.set_theme(true);
        state.scene_turn_stalled();
    }),
    ("chat-signed-out", |state| state.scene_chat_signed_out()),
    ("dark-chat-signed-out", |state| {
        state.set_theme(true);
        state.scene_chat_signed_out();
    }),
    ("chat-undo", |state| state.scene_chat_undo()),
    ("dark-chat-undo", |state| {
        state.set_theme(true);
        state.scene_chat_undo();
    }),
    ("chat-starters", |state| state.scene_chat_starters()),
    ("dark-chat-starters", |state| {
        state.set_theme(true);
        state.scene_chat_starters();
    }),
    ("chat-auto-approved", |state| {
        state.scene_chat_auto_approved()
    }),
    ("dark-chat-auto-approved", |state| {
        state.set_theme(true);
        state.scene_chat_auto_approved();
    }),
];

impl State {
    /// Scene: long English skill names and descriptions, many rows, the third row highlighted.
    fn scene_slash_popup_long(&mut self) {
        use crate::slash_popup::SlashSuggestionKind::Skill;
        self.scene_slash_rows(
            "/skill:",
            &[
                (
                    "/skill:cross-platform-release-engineering-checklist",
                    "Walk the full release checklist for every supported platform before tagging a build",
                    Skill,
                ),
                (
                    "/skill:internal-documentation-architecture-decision-records-summarizer",
                    "Summarize the architecture decision records for a topic and list open questions",
                    Skill,
                ),
                (
                    "/skill:security-review",
                    "Review code changes for injection, secrets and unsafe deserialization",
                    Skill,
                ),
                ("/skill:x", "", Skill),
                (
                    "/skill:a-long-skill-name-with-a-short-description",
                    "Short one",
                    Skill,
                ),
                ("/skill:tail-row", "Last row of many", Skill),
                ("/skill:final-row", "The final row", Skill),
            ],
            2,
        );
    }

    /// Pretend a turn runs, streaming into `slot` (view tests): a turn with no provider behind it.
    pub fn simulate_turn(&mut self, slot: Option<(usize, usize)>) {
        self.end_simulated_turn();
        let index = slot.map_or_else(|| self.active_index(), |(session, _)| session);
        let id = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
            .unwrap_or_default();
        // No slot: an index no message has, so nothing is drawn as streaming.
        let mut run = crate::turn_machine::Run::new(
            None,
            Arc::new(AtomicBool::new(false)),
            self.ws.cwd.clone(),
            slot.map_or(usize::MAX, |(_, message)| message),
        );
        run.id = self.chat.turn.next_id();
        let _ = self.chat.turn.begin(&id, run);
    }

    /// End a [`State::simulate_turn`].
    pub fn end_simulated_turn(&mut self) {
        for id in self.chat.turn.sessions() {
            self.chat.turn.abort(&id);
        }
    }

    pub(crate) fn scene_context_menu(&mut self) {
        self.handle_context(700.0, 180.0, Some("session.0".into()));
    }

    /// The Context panel open over a seeded session with tool activity and usage.
    pub(crate) fn scene_context_panel(&mut self) {
        if let Some(session) = self.active_session_mut()
            && !session
                .messages
                .iter()
                .any(|msg| crate::model::is_compact_summary(&msg.text))
        {
            let mut pinned = Msg::system(format!(
                "{}\n- User: make the stream reconnect after silence\n- Assistant: updated stream.ts and backoff.ts",
                crate::model::COMPACT_MARKER
            ));
            pinned.tokens = 320;
            pinned.cached_tokens = 256;
            pinned.cost_usd = 0.0012;
            session.messages.insert(0, pinned);
            session.updated = lumen_core::timeutil::now_secs();
        }
        self.open_context_panel();
    }

    pub(super) fn scene_onboarding_step(&mut self, step: OnboardingStep) {
        self.open_onboarding();
        self.onboarding_go(step);
    }

    /// Scene: the outline of a chat with several prompts.
    pub(crate) fn scene_prompt_outline(&mut self) {
        self.new_session();
        let turns = [
            "Find why the retry delay never resets.",
            "Cap the retry delay at 30 seconds.",
            "Add a test for the cap.",
            "Update the changelog entry.",
        ];
        if let Some(session) = self.active_session_mut() {
            session.messages = turns
                .into_iter()
                .flat_map(|ask| [Msg::user(ask), Msg::assistant("Done.")])
                .collect();
        }
        self.open_prompt_outline();
    }

    /// Scene: the image lightbox over the chat, zoomed and rotated once, with its controls.
    pub(crate) fn scene_chat_lightbox(&mut self) {
        self.scene_chat_rich();
        self.composer
            .pending_images
            .push(lumen_provider::ImageAttachment {
                name: "diagram.png".into(),
                media_type: "image/png".into(),
                data: LIGHTBOX_PNG.into(),
            });
        self.open_pending_image(0);
        self.zoom_image_lightbox(1.25);
        self.rotate_image_lightbox(true);
    }

    pub(super) fn scene_approval_delete(&mut self) {
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![
                Msg::user("Clean up the old build output."),
                Msg::assistant("I will remove the build folder."),
            ];
        }
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            let id = self
                .chat
                .approval
                .gate
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                + 1;
            inner.pending.push(Arc::new(PendingApproval {
                id,
                tool: "run_command".into(),
                preview: None,
                detail: "rm -rf build dist".into(),
                owner: MAIN_TURN_OWNER,
            }));
        }
        self.simulate_turn(None);
    }

    pub(super) fn scene_turn_stalled(&mut self) {
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![
                Msg::user("Add a dark mode switch to the settings page."),
                Msg::assistant("Looking at how the settings page is built."),
            ];
        }
        let slot = (self.active_index(), 1);
        self.simulate_turn(Some(slot));
        self.store.clock.freeze();
        let id = self.active_session_id();
        if let Some(machine) = self.chat.turn.chat_mut(&id) {
            machine.backdate(Duration::from_secs(160));
            machine.backdate_progress(Duration::from_secs(100));
        }
    }

    pub(super) fn scene_chat_signed_out(&mut self) {
        self.new_session();
        let failure =
            lumen_provider::Failure::from_text("API error: HTTP 401: authentication_error");
        let mut failed = Msg::assistant(crate::errors::friendly_error(&failure, "OpenGateway"));
        failed.error = true;
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![Msg::user("Explain this project."), failed];
        }
    }

    pub(super) fn scene_chat_undo(&mut self) {
        self.scene_chat_rollup();
        let session = self.active_session_id();
        if let Some(turn) = self.turn_checkpoint(&session, 1).map(|turn| turn.id) {
            self.request_undo_turn_files(turn);
        }
    }

    pub(super) fn scene_chat_starters(&mut self) {
        // A first launch with its folder listed: seeded projects, nothing ever sent.
        self.scene_workspaces();
        self.fleet.agents.clear();
        self.chats.sessions.clear();
        self.new_session();
    }

    pub(super) fn scene_chat_auto_approved(&mut self) {
        self.new_session();
        let mut reply = Msg::assistant("The tests pass.");
        reply.decisions = [
            (
                "replace_in_file",
                "replace_in_file src/backoff.rs",
                "accept_edits",
            ),
            ("run_command", "run_command cargo test", "saved_rule"),
        ]
        .into_iter()
        .map(|(tool, detail, by)| lumen_core::session::Decision {
            tool: tool.into(),
            detail: detail.into(),
            allowed: true,
            by: Some(by.into()),
        })
        .collect();
        let id = self.active_session_id();
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![Msg::user("Fix the retry delay."), reply];
        }
        self.toggle_details(format!("{id}:1:auto"));
    }
}
