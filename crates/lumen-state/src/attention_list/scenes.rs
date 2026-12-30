//! Scenes of the attention rows. The words here are what a bot or a worker asked, so this
//! file is named for the Korean coverage gate to read them as user data.

use std::sync::PoisonError;

use super::{AttentionItem, AttentionOwner, ResolvedAttention, Waiter};
use crate::State;

impl State {
    /// Scene: a bot and a worker waiting, and a worker's request a paired phone answered.
    pub(crate) fn scene_attention(&mut self) {
        self.scene_multi_agent();
        let item = |id, owner, tool: &str, detail: &str| AttentionItem {
            id,
            owner,
            tool: tool.to_owned(),
            detail: detail.to_owned(),
            expires: None,
        };
        let worker = |task: &str| AttentionOwner::Worker {
            run: "r-7f3a".to_owned(),
            task: task.to_owned(),
        };
        let bot = item(
            9_001,
            AttentionOwner::Bot {
                conversation: "Release desk".to_owned(),
            },
            "run_command",
            "cargo test --offline --workspace -- --nocapture",
        );
        let waiting = item(9_002, worker("notes"), "permission", "cargo fmt --all");
        let answered = item(9_003, worker("verify"), "permission", "rm -rf target/debug");
        let now = self.store.clock.now();
        let mut external = self
            .chat
            .approval
            .gate
            .external
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        external.fixed = true;
        external.items = vec![
            (Waiter::Bot(1), bot),
            (
                Waiter::Permission {
                    run: "r-7f3a".to_owned(),
                    request: "p1".to_owned(),
                },
                waiting,
            ),
        ];
        external.resolved = vec![(
            now,
            ResolvedAttention {
                item: answered,
                allowed: true,
                by: "phone",
            },
        )];
    }

    /// Scene: [`Self::scene_attention`] with a long command opened, long names, a two-line
    /// answered request and unanswered time-outs, the cases a short window has to hold.
    pub(crate) fn scene_attention_long(&mut self) {
        self.scene_attention();
        let command = (0..60)
            .map(|n| format!("./scripts/check.sh --crate=crate_{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let key = crate::approval_reading::approval_text_key(&command);
        {
            let mut external = self
                .chat
                .approval
                .gate
                .external
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some((_, item)) = external.items.first_mut() {
                item.detail = command;
                item.owner = AttentionOwner::Bot {
                    conversation: "Release desk for the quarterly platform migration and the rollback plan that nobody has read to the end yet".to_owned(),
                };
            }
            if let Some((_, ended)) = external.resolved.first_mut() {
                ended.item.owner = AttentionOwner::Worker {
                    run: "r-7f3a".to_owned(),
                    task: "verify-everything-before-the-release-goes-out ".repeat(4),
                };
                ended.item.detail = "echo ok\nrm -rf target/debug".to_owned();
            }
            external.missed = vec![9_010, 9_011];
        }
        self.show_approval_part(key, 0, false);
    }
}
