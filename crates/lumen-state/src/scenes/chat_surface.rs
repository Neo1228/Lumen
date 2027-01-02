//! Chat-surface scenes: an empty session, a transcript with every tool phase and an error, and a
//! busy turn with queued prompts, staged images and the todo panel.

use lumen_core::session::{Msg, ToolNote};
use lumen_provider::ImageAttachment;
use lumen_provider::todo::{TodoItem, TodoStatus};

use crate::State;
use crate::chat::PendingPrompt;

/// 2026-12-20 15:42 UTC: the pinned "now" of the chat scenes.
const SCENE_NOW: u64 = 1_797_781_320;

fn tool(name: &str, detail: &str, status: &str) -> ToolNote {
    ToolNote {
        id: String::new(),
        parent: String::new(),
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
        answer.timestamp = SCENE_NOW - 3 * 3_600;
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
        self.transcript.chat_extras.clock_pin = Some(SCENE_NOW as i64);
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer, failed];
        }
        // The rate limit lifts at 22:45 UTC on 2100-01-01: a reset that never passes in a scene.
        self.scene_usage_limit(4_102_526_700, 100);
    }

    /// A finished turn with completed tools, then a table, quote, link, heading, lists and a
    /// fenced block: the markdown surface in one reply.
    /// A Korean answer under the Korean interface: where Hangul wraps, and how its lines sit.
    pub(crate) fn scene_chat_korean(&mut self) {
        self.new_session();
        let ask = Msg::user(
            "노트북을 덮었다 열면 이벤트 스트림이 끊기고 사이드바가 갱신되지 않습니다. 원인을 찾아 고쳐 주세요.",
        );
        let mut answer = Msg::assistant(
            "서버는 10초마다 하트비트를 보내지만 `stream.ts`는 `error` 이벤트가 있을 때만 다시 연결합니다. 기기가 잠들면 TCP 연결이 반만 열린 상태로 남아 브라우저는 오류를 보지 못하고 계속 기다립니다.\n\n\
             ## 원인\n\n문제를 키우는 작은 결함이 두 가지 더 있습니다.\n\n\
             - 재시도 코드가 메시지를 받을 때마다 지연 시간을 처음으로 되돌려, 불안정한 서버에 최고 속도로 재시도합니다.\n\
             - 첫 목록을 받기 전에 도착한 `session.updated` 이벤트는 사이드바가 버립니다.\n\n\
             ## 수정\n\n25초 동안 이벤트나 하트비트가 없으면 실패로 보고 스트림을 닫은 뒤 지연을 두고 다시 연결합니다.",
        );
        answer.timestamp = SCENE_NOW - 10 * 60;
        self.transcript.chat_extras.clock_pin = Some(SCENE_NOW as i64);
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer];
        }
    }

    pub(crate) fn scene_chat_md(&mut self) {
        self.new_session();
        let ask = Msg::user("Compare the two retry policies and run the tests.");
        let mut answer = Msg::assistant(
            "Both policies retry, but they differ in the delay:\n\n\
             | Policy | First delay | Cap |\n|---|---|---|\n\
             | `fixed` | 1s | none |\n| `backoff` | 250ms | 30s |\n\n\
             > Reset the delay only after a stable connection.\n\n\
             See [the retry notes](https://docs.invalid/retry) for the full rationale.\n\n\
             **The fix**\n\nTreat silence as failure:\n\n\
             - Silence hides a dead socket\n- Pings keep proxies open\n\
             - The `watchdog` closes it after a quiet period that wraps onto a second line in a narrow chat\n\n\
             1. Ping every 10s\n2. Close after 25s\n3. Reconnect with backoff\n\n\
             ```ts\nconst QUIET_MS = 25_000\nfunction watchdog(stream: Stream) {\n  return () => stream.close()\n}\n```",
        );
        answer.tools = vec![
            tool("read_file", "src/retry.rs", "completed"),
            tool("bash", "cargo test -p retry", "completed"),
            tool("edit_file", "src/backoff.rs", "completed"),
        ];
        answer.timestamp = SCENE_NOW - 10 * 60;
        self.transcript.chat_extras.clock_pin = Some(SCENE_NOW as i64);
        let session_id = self.active_session().map(|session| session.id.clone());
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer];
        }
        if let Some(session_id) = session_id {
            self.scene_turn_changes(&session_id, 1);
        }
    }

    /// A finished turn with the changed-files rollup, its first file unfolded to the real line
    /// diff read back from the checkpoint snapshots.
    pub(crate) fn scene_chat_rollup(&mut self) {
        self.new_session();
        let ask = Msg::user("Cap the retry delay at 30 seconds.");
        let mut answer =
            Msg::assistant("The delay now stops growing at 30 seconds, and a test pins it.");
        answer.timestamp = SCENE_NOW - 2 * 3_600;
        self.transcript.chat_extras.clock_pin = Some(SCENE_NOW as i64);
        let session_id = self.active_session().map(|session| session.id.clone());
        if let Some(session) = self.active_session_mut() {
            session.messages = vec![ask, answer];
        }
        if let Some(session_id) = session_id {
            self.scene_turn_changes(&session_id, 1);
            self.toggle_details(format!("{session_id}:1:roll.0"));
        }
    }

    /// Record the files the turn at message `index` changed, through the same checkpoint path a
    /// live turn uses, so the rollup card reads real snapshots.
    fn scene_turn_changes(&mut self, session_id: &str, index: usize) {
        use lumen_provider::FileChange;
        let changes = [
            (
                "src/backoff.rs",
                Some("pub fn delay(attempt: u32) -> u64 {\n    250 * 2u64.pow(attempt)\n}\n"),
                Some(
                    "pub const CAP_MS: u64 = 30_000;\n\npub fn delay(attempt: u32) -> u64 {\n    (250 * 2u64.pow(attempt)).min(CAP_MS)\n}\n",
                ),
            ),
            (
                "src/retry.rs",
                Some("use crate::backoff;\n\npub fn wait(attempt: u32) {\n    sleep(1000);\n}\n"),
                Some(
                    "use crate::backoff;\n\npub fn wait(attempt: u32) {\n    sleep(backoff::delay(attempt));\n}\n",
                ),
            ),
            (
                "tests/retry_cap.rs",
                None,
                Some(
                    "#[test]\nfn delay_stops_at_the_cap() {\n    assert_eq!(delay(20), 30_000);\n}\n",
                ),
            ),
        ];
        let cwd = self.ws.cwd.clone();
        self.chat.checkpoints.begin_turn(session_id, index, &cwd);
        for (path, before, after) in changes {
            let removed = before.map_or(0, |text| text.lines().count() as u32);
            let added = after.map_or(0, |text| text.lines().count() as u32);
            self.chat.checkpoints.record_change(
                session_id,
                FileChange {
                    path: path.into(),
                    before: before.map(|text| text.as_bytes().to_vec()).into(),
                    after: after.map(|text| text.as_bytes().to_vec()).into(),
                    added,
                    removed,
                    executable: false,
                },
            );
        }
        self.chat.checkpoints.commit_turn(session_id);
    }

    /// A finished turn folded under "Worked for", then a running one with its current step.
    pub(crate) fn scene_chat_working(&mut self) {
        self.new_session();
        let tool = |id: &str, name: &str, detail: &str, status: &str| ToolNote {
            id: id.into(),
            parent: String::new(),
            name: name.into(),
            detail: detail.into(),
            status: status.into(),
            result: String::new(),
        };
        let mut done = Msg::assistant("The delay now stops growing at 30 seconds.");
        done.tools = vec![
            tool("a", "read_file", "src/backoff.rs", "done"),
            tool("b", "replace_in_file", "src/backoff.rs", "done"),
        ];
        done.worked_secs = Some(154);
        let mut running = Msg::assistant("Running the tests now.");
        running.tools = vec![tool("c", "run_command", "cargo test", "running")];
        running.cost_usd = 0.042;
        if let Some(session) = self.active_session_mut() {
            session.title = "Cap the retry delay".into();
            session.messages = vec![
                Msg::user("Cap the retry delay at 30 seconds."),
                done,
                Msg::user("Now run the tests."),
                running,
            ];
        }
        let slot = (self.active_index(), 3);
        self.simulate_turn(Some(slot));
        // The elapsed time on the activity line must not move between renders.
        self.store.clock.freeze();
        let id = self.active_session_id();
        if let Some(machine) = self.chat.turn.chat_mut(&id) {
            machine.backdate(std::time::Duration::from_secs(130));
        }
    }

    /// What the running reply of the `chat-working` scene has cost; 0 for no known price.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scene_set_reply_cost(&mut self, cost_usd: f64) {
        if let Some(reply) = self
            .active_session_mut()
            .and_then(|session| session.messages.last_mut())
        {
            reply.cost_usd = cost_usd;
        }
    }

    /// A running turn with two queued prompts, two staged images and a todo list.
    pub(crate) fn scene_chat_busy(&mut self) {
        self.scene_chat_rich();
        self.simulate_turn(None);
        for text in [
            "Then update the changelog",
            "And bump the version\nkeep the tag format as it is",
            "Finally open the pull request",
        ] {
            self.chat.turn.queue.push_back(PendingPrompt {
                text: text.into(),
                workspace: None,
                session: None,
                remote: None,
                notes: Vec::new(),
                held: false,
                terminal: None,
                model: None,
            });
        }
        for name in ["error.png", "trace.png"] {
            self.composer.pending_images.push(ImageAttachment {
                name: name.into(),
                media_type: "image/png".into(),
                data: String::new(),
            });
        }
        let items = [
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
        self.chat.load_todos(self.ws.cwd.clone(), None, items);
        self.composer.draft = "Also check the".into();
    }
}
