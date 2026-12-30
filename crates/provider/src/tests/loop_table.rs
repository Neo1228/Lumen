//! One table of agent loop behaviour, run over every wire.

use std::sync::atomic::Ordering;

use lumen_common::ToolStatus;
use lumen_common::testutil::{TestDir, http};
use serde_json::json;

use super::wires::{AGENTIC, ALL, Step, WireCase};
use crate::types::{ChatEvent, ProviderError};

fn workspace(tag: &str) -> TestDir {
    let dir = TestDir::with_prefix("lumen-loop", tag).canonical();
    std::fs::write(dir.join("a.txt"), "alpha\n").expect("write");
    std::fs::write(dir.join("b.txt"), "old-content\n").expect("write");
    dir
}

fn done(events: &[ChatEvent]) -> Option<&str> {
    events.iter().find_map(|event| match event {
        ChatEvent::Done { text } => Some(text.as_str()),
        _ => None,
    })
}

fn read(path: &str) -> (&'static str, serde_json::Value) {
    ("read_file", json!({"path": path}))
}

#[test]
fn a_tool_call_runs_and_its_result_goes_back() {
    for wire in AGENTIC {
        let dir = workspace("call");
        let steps = [
            Step::Calls("Looking.", vec![read("a.txt")]),
            Step::Say("Done."),
        ];
        let (events, bodies) = wire.run(&wire.request(&dir), &steps, |_| {});
        assert_eq!(done(&events), Some("Done."), "{wire:?}: {events:?}");
        assert!(bodies[1].contains("alpha"), "{wire:?}: {}", bodies[1]);
        assert!(
            events.iter().any(
                |event| matches!(event, ChatEvent::ToolRound(round) if round.calls.len() == 1)
            ),
            "{wire:?}"
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                ChatEvent::Usage {
                    input_tokens: 20,
                    output_tokens: 4,
                    ..
                }
            )),
            "{wire:?}: {events:?}"
        );
    }
}

/// The second file changes once the first result is shown: reads that ran together saw the old
/// content.
#[test]
fn reads_of_one_message_run_together() {
    for wire in AGENTIC {
        let dir = workspace("parallel");
        let steps = [
            Step::Calls("", vec![read("a.txt"), read("b.txt")]),
            Step::Say("ok"),
        ];
        let (_, bodies) = wire.run(&wire.request(&dir), &steps, |event| {
            if matches!(event, ChatEvent::Tool(tool) if tool.status == ToolStatus::Done) {
                std::fs::write(dir.join("b.txt"), "new-content\n").expect("write");
            }
        });
        assert!(
            bodies.len() == 2 && bodies[1].contains("old-content"),
            "{wire:?}: {:?}",
            bodies.get(1).map(|b| b.split("\"messages\"").nth(1))
        );
        assert!(!bodies[1].contains("new-content"), "{wire:?}");
    }
}

#[test]
fn stopping_a_turn_ends_it_without_an_answer() {
    for wire in ALL {
        let dir = workspace("cancel");
        let request = wire.request(&dir);
        let cancel = std::sync::Arc::clone(&request.cancel);
        let base = http::serve_replies(vec![String::new()], move |_| {
            cancel.store(true, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
        let mut events = Vec::new();
        let ended = wire.send(&base, &request, &mut |event| events.push(event));
        assert!(
            matches!(ended, Err(ProviderError::Cancelled)),
            "{wire:?}: {ended:?}"
        );
        assert_eq!(done(&events), None, "{wire:?}");
    }
}

#[test]
fn a_passing_failure_is_retried() {
    for wire in ALL {
        let dir = workspace("retry");
        let (events, bodies) = wire.run(
            &wire.request(&dir),
            &[Step::RateLimited, Step::Say("ok")],
            |_| {},
        );
        // The gateway's key and base rotation takes a first refusal instead.
        if wire == WireCase::Gateway {
            assert_eq!((bodies.len(), done(&events)), (1, None), "{events:?}");
        } else {
            assert_eq!(bodies.len(), 2, "{wire:?}: {events:?}");
            assert_eq!(done(&events), Some("ok"), "{wire:?}");
        }
    }
}

#[test]
fn a_cut_off_reply_is_continued() {
    for wire in ALL {
        // Ollama answers whole, so a broken one showed nothing to go on from.
        let rest = if wire == WireCase::Ollama {
            "Hello"
        } else {
            "lo"
        };
        for (first, second) in [
            (Step::Length("Hel"), Step::Say("lo")),
            (Step::Cut("Hel"), Step::Say(rest)),
        ] {
            let dir = workspace("cut");
            let (events, bodies) = wire.run(&wire.request(&dir), &[first, second], |_| {});
            assert_eq!(bodies.len(), 2, "{wire:?}: {events:?}");
            assert_eq!(done(&events), Some("Hello"), "{wire:?}: {events:?}");
        }
    }
}

#[test]
fn a_task_call_runs_a_subagent_on_the_same_wire() {
    for wire in AGENTIC {
        let dir = workspace("subagent");
        let task = json!({"role": "scout", "prompt": "look around"});
        let steps = [
            Step::Calls("", vec![("task", task)]),
            Step::Say("found it"),
            Step::Say("done"),
        ];
        let (events, bodies) = wire.run(&wire.request(&dir), &steps, |_| {});
        assert_eq!(done(&events), Some("done"), "{wire:?}: {events:?}");
        assert!(bodies[1].contains("look around"), "{wire:?}");
        // A subagent cannot delegate again.
        assert!(!bodies[1].contains("\"task\""), "{wire:?}: {}", bodies[1]);
        assert!(bodies[2].contains("found it"), "{wire:?}: {}", bodies[2]);
        assert!(
            events.iter().any(|event| matches!(
                event,
                ChatEvent::Tool(tool) if tool.name == "task" && tool.status == ToolStatus::Done
            )),
            "{wire:?}"
        );
    }
}
