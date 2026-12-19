//! Chat-surface scenes: an empty session, a transcript with every tool phase and an error, and a
//! busy turn with queued prompts, staged images and the todo panel.

use lumen_core::session::{Msg, ToolNote};
use lumen_provider::ImageAttachment;
use lumen_provider::todo::{TodoItem, TodoStatus};

use crate::State;
use crate::chat::PendingPrompt;

fn tool(name: &str, detail: &str, status: &str) -> ToolNote {
    ToolNote {
        name: name.into(),
        detail: detail.into(),
        status: status.into(),
        result: String::new(),
    }
}

impl State {
    /// A fresh session with nothing in it.
    pub(crate) fn scene_chat_empty(&mut self) {
        self.new_session();
    }

    /// A transcript with every tool phase, a table, a link, a quote and an error reply.
    pub(crate) fn scene_chat_rich(&mut self) {
        self.new_session();
        let mut ask = Msg::user("Compare the two retry policies and run the tests.");
        ask.images.clear();
        let mut answer = Msg::assistant(
            "Both policies retry, but they differ in the delay:\n\n\
             | Policy | First delay | Cap |\n|---|---|---|\n\
             | `fixed` | 1s | none |\n| `backoff` | 250ms | 30s |\n\n\
             > Reset the delay only after a stable connection.\n\n\
             See [the retry notes](https://docs.invalid/retry) for the full rationale.",
        );
        answer.thought = "Check both modules before answering.".into();
        answer.thought_secs = Some(3);
        answer.tools = vec![
            tool("read_file", "src/retry.rs", "completed"),
            tool("grep", "backoff", "completed"),
            tool("bash", "cargo test -p retry", "completed"),
            tool("edit_file", "src/backoff.rs", "failed"),
            tool("web_fetch", "https://docs.rs/backoff", "running"),
        ];
        let mut failed = Msg::assistant("The provider returned 429: rate limit reached.");
        failed.error = true;
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer, failed];
        }
    }

    /// A running turn with two queued prompts, two staged images and a todo list.
    pub(crate) fn scene_chat_busy(&mut self) {
        self.scene_chat_rich();
        self.simulate_turn(None);
        for text in ["Then update the changelog", "And bump the version"] {
            self.turn.queue.push_back(PendingPrompt {
                text: text.into(),
                workspace: None,
                session: None,
            });
        }
        for name in ["error.png", "trace.png"] {
            self.pending_images.push(ImageAttachment {
                name: name.into(),
                media_type: "image/png".into(),
                data: String::new(),
            });
        }
        self.todos = [
            ("Read the retry module", TodoStatus::Completed),
            ("Compare the delay caps", TodoStatus::InProgress),
            ("Update the changelog", TodoStatus::Pending),
        ]
        .into_iter()
        .map(|(content, status)| TodoItem {
            content: content.into(),
            status,
        })
        .collect();
        self.todos_stamp = Some((self.cwd.clone(), None));
        self.draft = "Also check the".into();
    }
}
