//! Release-mode measurement of the SSE hot path (`cargo test --release -p lumen-provider
//! sse_chunk_parse_share -- --ignored --nocapture`): what share of the CPU cost of a stream is
//! the per-chunk parse, and how the typed borrowed reader compares with the `Value` reader.

use std::hint::black_box;
use std::io::{BufReader, Cursor};
use std::time::Instant;

use crate::openai::{StreamState, process_sse_payload};
use crate::sse::{SseChunk, SseReader, parse_sse_payload, value_chunk};

const CHUNKS: usize = 100_000;

fn chunk(index: usize) -> String {
    format!(
        concat!(
            r#"{{"id":"chatcmpl-9f3b2c1a","object":"chat.completion.chunk","created":1766000000,"#,
            r#""model":"vendor/model-name","system_fingerprint":"fp_1234567890","#,
            r#""choices":[{{"index":0,"delta":{{"role":"assistant","content":"token {} "}},"#,
            r#""logprobs":null,"finish_reason":null}}],"usage":null}}"#
        ),
        index
    )
}

#[test]
#[ignore = "release-mode measurement; run with --release --ignored --nocapture"]
fn sse_chunk_parse_share() {
    let mut wire = String::new();
    let payloads: Vec<String> = (0..CHUNKS).map(chunk).collect();
    for payload in &payloads {
        wire.push_str("data: ");
        wire.push_str(payload);
        wire.push_str("\n\n");
    }
    wire.push_str("data: [DONE]\n\n");

    let start = Instant::now();
    let mut reader = SseReader::new(BufReader::new(Cursor::new(wire.as_bytes())));
    let mut framed = 0usize;
    while let Ok(Some(payload)) = reader.next_payload() {
        framed += black_box(payload).len();
    }
    let framing = start.elapsed();

    let start = Instant::now();
    let mut deltas = 0usize;
    for payload in &payloads {
        deltas += black_box(parse_sse_payload(payload))
            .delta
            .map_or(0, |d| d.len());
    }
    let parsing = start.elapsed();

    let start = Instant::now();
    for payload in &payloads {
        deltas += black_box(value_chunk(payload, SseChunk::default()))
            .delta
            .map_or(0, |d| d.len());
    }
    let value_parsing = start.elapsed();

    let start = Instant::now();
    let mut state = StreamState::default();
    let mut reader = SseReader::new(BufReader::new(Cursor::new(wire.as_bytes())));
    let mut events = 0usize;
    while let Ok(Some(payload)) = reader.next_payload() {
        let _ = process_sse_payload(&payload, &mut state, &mut |event| {
            black_box(&event);
            events += 1;
        });
    }
    let whole = start.elapsed();

    let share = parsing.as_secs_f64() / whole.as_secs_f64() * 100.0;
    println!(
        "{CHUNKS} chunks, {framed} B framed, {deltas} B delta: framing {framing:?}, \
         typed parse {parsing:?} ({:.0} ns/chunk), Value parse {value_parsing:?} ({:.0} ns/chunk), \
         whole stream {whole:?} (typed parse = {share:.0}% of it, {events} events)",
        parsing.as_nanos() as f64 / CHUNKS as f64,
        value_parsing.as_nanos() as f64 / CHUNKS as f64
    );
    assert!(state.done);
}
