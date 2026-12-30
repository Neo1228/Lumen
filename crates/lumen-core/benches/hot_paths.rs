//! Hot paths of the chat lane: parsing a streaming reply and a composer keystroke.

mod common;

use common::case;
use lumen_core::markdown::{parse_blocks, plain_message};
use lumen_core::textfield::{Lines, TextField, wrap};

/// A reply of about `bytes`, the fixture of `apps/lumen/src/view/tests/perf_budget.rs`.
fn long_reply(bytes: usize) -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.len() < bytes {
        text.push_str(&format!(
            "Paragraph {n} explains the change with `code` and **bold** words that wrap over more \
             than one line at the width of the chat lane.\n\n```rust\nfn step_{n}(x: u32) -> u32 \
             {{ x + {n} }}\n```\n\n- point one\n- point two\n\n"
        ));
        n += 1;
    }
    text
}

fn main() {
    let reply = long_reply(80_000);
    case("markdown/stream_frame_80kb", || {
        plain_message(&parse_blocks(&reply))
    });

    // Prose without inline markers, and a line of closers that never find an opener.
    let prose =
        "A sentence of plain prose that carries no inline markers at all.\n\n".repeat(1_200);
    case("markdown/plain_prose_80kb", || {
        plain_message(&parse_blocks(&prose))
    });
    let closers = "word* ".repeat(2_700);
    case("markdown/unmatched_closers_16kb", || {
        plain_message(&parse_blocks(&closers))
    });

    // A keystroke with 80 KB of pasted context in the composer: edit, then wrap for drawing.
    let mut field = TextField::with_text(Lines::Multi, &reply);
    let measure = |text: &str| text.chars().count() as f32 * 7.0;
    case("composer/keystroke_80kb_context", || {
        field.insert("x");
        let layout = wrap::layout(field.text(), 720.0, &measure);
        field.undo();
        layout
    });
}
