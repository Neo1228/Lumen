//! Chat turns: system prompt, history, submit, streaming start/stop and @mentions.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::Instant;

use lumen_provider::HarnessMode;
use lumen_provider::{ChatEvent, ChatMessage, ChatRequest, ProviderRegistry, Role};

use lumen_core::markdown::{Block, closed_bytes, parse_blocks};
use lumen_core::timeutil::now_secs;

use crate::State;
use crate::approvals::Owner;
use crate::chat_compact::{
    CompactionPlan, SummaryOutcome, local_summary, pinned_summary, summarize_routed,
    summary_request,
};
use crate::chat_context::{
    Context, ShakenRow, applies_shake, base_system_prompt, build_context_for_model_with_images,
    compose_system_prompt, estimate_messages_for_model, estimate_tokens_for_model, expand_mentions,
    is_context_marker, marker_message, shaken_rows,
};
use crate::chat_shake::ShakeMode;
use crate::model::{Msg, NEW_SESSION_TITLE, RoleKind};
use crate::plugins::plugin_mcp_servers;
use crate::status::StatusMessage;
use crate::turn_machine::{Blocked, PhaseKind, Run};
use crate::util::{clamp_boundary, shorten};
use lumen_core::text::is_slash_command;

mod events;
mod markdown_cache;
mod queue;
mod spawn_turn;
mod state;
use events::*;
pub(crate) use events::{INTERRUPTED_NOTE, mark_interrupted};
#[cfg(test)]
pub(crate) use markdown_cache::MARKDOWN_CACHE_BYTES;
pub(crate) use markdown_cache::MarkdownCache;
use markdown_cache::*;
pub(crate) use queue::PendingPrompt;
use queue::*;
use spawn_turn::*;
pub(crate) use spawn_turn::{SPILL_DIR, TurnPrep, spawn_chat_turn, spawn_joined_turn};

/// Prompts held while a turn runs; the oldest is dropped past this (matches the CLI queue cap).
pub(super) const MAX_PENDING_PROMPTS: usize = 32;

/// Events a provider thread may have queued for the UI before it is made to wait: a stalled UI thread
/// slows the stream down instead of letting an unbounded queue grow.
const CHAT_EVENT_QUEUE: usize = 512;

#[cfg(test)]
mod stream_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn a_stalled_consumer_slows_the_provider_instead_of_growing_the_queue() {
        let total = CHAT_EVENT_QUEUE * 4;
        let finished = Arc::new(AtomicBool::new(false));
        let worker_done = Arc::clone(&finished);
        let rx = stream_events(move |emit| {
            for n in 0..total {
                emit(ChatEvent::Delta(n.to_string()));
            }
            worker_done.store(true, Ordering::SeqCst);
        });
        // Nobody reads: an unbounded queue lets the worker finish at once, a bounded one parks it.
        let start = Instant::now();
        while !finished.load(Ordering::SeqCst) && start.elapsed() < Duration::from_millis(200) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !finished.load(Ordering::SeqCst),
            "the worker queued {total} events without a reader"
        );
        // Reading releases it, in order, and the stream ends with the synthetic `Done`.
        let events: Vec<ChatEvent> = rx.iter().collect();
        assert_eq!(events.len(), total + 1);
        assert_eq!(events.first(), Some(&ChatEvent::Delta("0".into())));
        assert!(matches!(events.last(), Some(ChatEvent::Done { text }) if text.is_empty()));
    }

    #[test]
    fn dropping_the_receiver_ends_a_blocked_worker() {
        let ended = Arc::new(AtomicBool::new(false));
        let worker_ended = Arc::clone(&ended);
        let rx = stream_events(move |emit| {
            for _ in 0..CHAT_EVENT_QUEUE * 2 {
                emit(ChatEvent::Delta("x".into()));
            }
            worker_ended.store(true, Ordering::SeqCst);
        });
        drop(rx);
        let start = Instant::now();
        while !ended.load(Ordering::SeqCst) {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "worker still blocked after the receiver was dropped"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_provider_that_ends_silently_still_gets_a_terminal_event() {
        let rx = stream_events(|emit| emit(ChatEvent::Status("hi".into())));
        let events: Vec<ChatEvent> = rx.iter().collect();
        assert_eq!(events.len(), 2);
        assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
    }
}

#[cfg(test)]
mod markdown_stream_tests {
    use super::*;

    /// A reply made of every construct the parser knows, long enough to be followed.
    fn reply() -> String {
        let mut text = String::new();
        for n in 0..60 {
            text.push_str(&format!(
                "## Step {n}\n\nThe timer is re-armed in `state.rs` for turn {n} and the words \
                 wrap over a line.\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n> more\n\n\
                 | a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn a() {{\n\n    b();\n}}\n```\n\r\n\
                 ```\n\nstill code\n\n  ```\nafter the fence\n"
            ));
        }
        text.push_str("\n\n```text\nan open fence\n\nwith a blank line");
        text
    }

    #[test]
    fn a_growing_text_parses_to_what_the_whole_text_parses_to() {
        let text = reply();
        assert!(text.len() > 3 * MARKDOWN_STREAM_BYTES);
        let mut cache = MarkdownEntries::default();
        let mut at = 0;
        let mut step = 1;
        while at < text.len() {
            at = (at + step).min(text.len());
            while !text.is_char_boundary(at) {
                at += 1;
            }
            step = step % 97 + 13;
            assert_eq!(
                cache.parse(&text[..at]),
                parse_blocks(&text[..at]),
                "at {at}"
            );
        }
        assert!(
            cache
                .streams
                .iter()
                .any(|stream| stream.closed > text.len() / 2),
            "the head settles as the text grows"
        );
        // A text that only shares a start with a followed one is still read right.
        let other = format!("{}\n\nanother ending\n", &text[..text.len() / 2]);
        assert_eq!(cache.parse(&other), parse_blocks(&other));
    }

    #[test]
    fn only_blocks_the_parser_has_closed_are_settled() {
        assert_eq!(closed_bytes("one\n\ntwo\n"), "one\n\n".len());
        // The next line may still join the block above, or turn it into something else.
        assert_eq!(closed_bytes("one\n-"), 0);
        assert_eq!(closed_bytes("- a\n\n- b\n"), 0);
        assert_eq!(closed_bytes("````\n```\n\ntext\n"), 0);
        assert_eq!(closed_bytes("x\n\n```\n\ny\n"), "x\n\n".len());
        assert_eq!(closed_bytes("intro\n7. seven\n"), "intro\n".len());
    }

    /// Pieces a transcript is made of, including ones that change what the lines before mean.
    const PIECES: [&str; 28] = [
        "plain words ",
        "**강조**는 ",
        "**\"따옴표\"**는 ",
        "`code` ",
        "\n",
        "\n",
        "\n\n",
        "\r\n",
        "- item\n",
        "  - nested\n",
        "  continued\n",
        "1. one\n",
        "7. seven\n",
        "> quote\n",
        "# title\n",
        "---\n",
        "===\n",
        "-",
        "```\n",
        "````md\n",
        "~~~\n",
        "| a | b |\n",
        "|---|---|\n",
        "    indented\n",
        "<div>\n",
        "[a]: https://docs.invalid\n",
        "7",
        ". ",
    ];

    #[test]
    fn random_chunks_parse_to_what_the_whole_text_parses_to() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for round in 0..24 {
            let mut text = String::new();
            while text.len() < 3 * MARKDOWN_STREAM_BYTES {
                text.push_str(PIECES[next(PIECES.len())]);
                // Close what was opened now and then, so most of the text is not one fence.
                if next(40) == 0 {
                    text.push_str("\n````\n\n~~~\n\nclosing words\n\n");
                }
            }
            let mut cache = MarkdownEntries::default();
            let mut at = 0;
            while at < text.len() {
                at = (at + 1 + next(160)).min(text.len());
                while !text.is_char_boundary(at) {
                    at += 1;
                }
                assert_eq!(
                    cache.parse(&text[..at]),
                    parse_blocks(&text[..at]),
                    "round {round} at {at}"
                );
            }
        }
    }
}
