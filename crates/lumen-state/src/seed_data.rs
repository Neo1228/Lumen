//! Seed data seeded for scenes and first run.

use crate::model::{Msg, Session, ToolNote};
use lumen_core::timeutil::now_secs;

pub(super) fn session(title: &str, badge: &str, color: u8, messages: Vec<Msg>) -> Session {
    Session {
        extra: Default::default(),
        id: String::new(),
        parent_id: None,
        title: title.into(),
        badge: badge.into(),
        badge_color: color,
        messages,
        updated: now_secs(),
        unread: false,
    }
}

pub(super) fn seed_sample_data() -> (Vec<Session>, u64, f64) {
    let fix = vec![
        Msg::user(
            "The event stream drops after the laptop sleeps, and the sidebar stops updating until I reload. Can you find out why and fix it?",
        ),
        {
            let mut msg = Msg::assistant(
                "I'll start with how the client opens the stream and what it does when it goes quiet.\n\n## What's happening\n\nThe server sends a heartbeat every **10 seconds**, but `stream.ts` only reconnects on an `error` event. When the machine sleeps, the TCP connection goes half-open: the browser never sees an error, so the client waits forever.\n\nTwo smaller problems make it worse:\n\n- `backoff.ts` resets its delay on every message, so a flapping server is retried at full speed.\n- The sidebar store ignores `session.updated` events that arrive before the first list fetch.\n\n## The fix\n\nTreat silence as failure. If no event or heartbeat arrives for 25 seconds, close the stream and reconnect with backoff:\n\n```ts\nconst QUIET_MS = 25_000\n\nfunction watchdog(stream: EventStream, reconnect: () => void) {\n  let timer = setTimeout(fire, QUIET_MS)\n\n  function fire() {\n    stream.close()\n    reconnect()\n  }\n\n  return () => clearTimeout(timer)\n}\n```\n",
            );
            msg.thought = "Inspecting stream.ts, backoff.ts and the sidebar store.".into();
            msg.thought_secs = Some(4);
            msg.tools = vec![
                ToolNote {
                    id: String::new(),
                    parent: String::new(),
                    name: "read_file".into(),
                    detail: "src/stream.ts".into(),
                    status: "done".into(),
                    result: String::new(),
                },
                ToolNote {
                    id: String::new(),
                    parent: String::new(),
                    name: "read_file".into(),
                    detail: "src/backoff.ts".into(),
                    status: "done".into(),
                    result: String::new(),
                },
                ToolNote {
                    id: String::new(),
                    parent: String::new(),
                    name: "search".into(),
                    detail: "session.updated".into(),
                    status: "done".into(),
                    result: String::new(),
                },
            ];
            msg.tokens = 12_400;
            msg.cost_usd = 0.42;
            msg
        },
    ];

    let other = |title: &str, badge: &str, color: u8, text: &str| {
        session(
            title,
            badge,
            color,
            vec![
                Msg::user(text),
                Msg::assistant(
                    "I can continue from here. Ask a follow-up or run a command to inspect the workspace.",
                ),
            ],
        )
    };

    let sessions = vec![
        session("Fix flaky reconnect in the event stream", "L", 0, fix),
        other(
            "Sidebar shows stale session titles",
            "L",
            0,
            "Session titles do not update after a rename from another window.",
        ),
        other(
            "Migrate config loader to the new schema",
            "H",
            1,
            "Move the config loader to the v2 schema with a safe fallback.",
        ),
        other(
            "Add keyboard shortcuts to the command palette",
            "L",
            0,
            "Add Cmd+K and a small set of navigation shortcuts.",
        ),
        other(
            "Explain the tile cache eviction policy",
            "T",
            3,
            "Summarize how tile cache entries are evicted and why.",
        ),
        other(
            "Fix footnote numbering in exported PDFs",
            "Q",
            4,
            "Footnote markers restart after each page break in the PDF export.",
        ),
        other(
            "Retry uploads after a dropped connection",
            "H",
            1,
            "Uploads should resume with bounded exponential backoff.",
        ),
        other(
            "Profile scroll jank in long transcripts",
            "L",
            0,
            "Find the main-thread work causing dropped frames during scrolling.",
        ),
    ];
    (sessions, 64_600, 1.84)
}
