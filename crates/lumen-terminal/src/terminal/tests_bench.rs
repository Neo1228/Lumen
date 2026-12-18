//! Benchmarks (ignored by default): `cargo test -p lumen-terminal --release bench_ -- --ignored
//! --nocapture --test-threads 1`.
//!
//! Numbers recorded in the Round 15 report; the vt100 baseline came from the same workloads.

use super::*;
use crate::testutil::temp_dir;

const WORKLOAD_BYTES: usize = 50_000_000;

fn workload(name: &str) -> Vec<u8> {
    let unit: &[u8] = match name {
        "yes" => b"y\r\n",
        _ => b"\x1b[32mINFO\x1b[0m  2026-12-18 12:00:00 request handled path=/api/v1/items status=200 ms=12\r\n",
    };
    unit.iter().cycle().take(WORKLOAD_BYTES).copied().collect()
}

/// The parser alone: 50 MB through `Emulator::feed` in 64 KiB chunks.
#[test]
#[ignore = "benchmark"]
fn bench_parser_throughput() {
    for name in ["yes", "colour log"] {
        let data = workload(name);
        let mut emu = Emulator::new(40, 160);
        let started = Instant::now();
        for chunk in data.chunks(READ_CHUNK) {
            emu.feed(chunk);
        }
        let secs = started.elapsed().as_secs_f64();
        println!("parser {name:<12} {secs:.2}s = {:.0} MB/s", 50.0 / secs);
    }
}

/// What a frame pays while output floods in: snapshot cost of an unchanged and a streaming screen.
#[test]
#[ignore = "benchmark"]
fn bench_snapshot_cost() {
    for (rows, cols) in [(24u16, 120u16), (80, 240)] {
        let mut emu = Emulator::new(rows, cols);
        for row in 0..rows {
            emu.feed(
                format!(
                    "\x1b[{};1H\x1b[3{}m{}",
                    row + 1,
                    row % 8,
                    "abcdefghij".repeat(usize::from(cols) / 10)
                )
                .as_bytes(),
            );
        }
        let overlay = Overlay::default();
        let _ = emu.snapshot(&overlay);
        let mut idle = f64::MAX;
        let mut streaming = f64::MAX;
        for _ in 0..7 {
            let started = Instant::now();
            for _ in 0..200 {
                std::hint::black_box(emu.snapshot(&overlay).cells.len());
            }
            idle = idle.min(started.elapsed().as_secs_f64() * 1e6 / 200.0);
            let started = Instant::now();
            for n in 0..200 {
                emu.feed(format!("\r\nstreaming line {n}").as_bytes());
                std::hint::black_box(emu.snapshot(&overlay).cells.len());
            }
            streaming = streaming.min(started.elapsed().as_secs_f64() * 1e6 / 200.0);
        }
        println!(
            "snapshot {rows}x{cols}: unchanged {idle:.1} us, one new line per frame {streaming:.1} us"
        );
    }
}

/// Run `command` on a PTY and drain it like the UI would (poll + snapshot every millisecond).
/// Returns wall seconds and the longest frame cost in ms.
fn flood(command: &str) -> (f64, f64) {
    let mut session = TerminalSession::spawn_with_args(
        &std::env::temp_dir(),
        "/bin/sh",
        &["-c", command],
        40,
        160,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let started = Instant::now();
    let mut longest = Duration::ZERO;
    while !session.exited {
        let frame = Instant::now();
        session.poll();
        std::hint::black_box(session.snapshot(&Overlay::default()).cells.len());
        longest = longest.max(frame.elapsed());
        assert!(started.elapsed() < Duration::from_secs(180), "stuck");
        thread::sleep(Duration::from_millis(1));
    }
    (started.elapsed().as_secs_f64(), longest.as_secs_f64() * 1e3)
}

/// `yes | head -c 50MB` through a real PTY. This is bounded by the kernel (macOS hands the
/// reader ~3 bytes per `read` here), not by the parser: a bare `read` loop takes the same time.
#[test]
#[ignore = "benchmark"]
#[cfg(unix)]
fn bench_pty_yes_head_50mb() {
    let (secs, longest) = flood("yes | head -c 50000000");
    println!(
        "pty yes|head 50MB: {secs:.2}s = {:.1} MB/s, longest frame {longest:.2} ms",
        50.0 / secs
    );
}

/// 50 MB of 90-column log lines written by `cat` (large writes): the PTY itself is not the limit.
#[test]
#[ignore = "benchmark"]
#[cfg(unix)]
fn bench_pty_cat_50mb() {
    let dir = temp_dir("bench");
    let file = dir.join("log.txt");
    let line = "INFO  2026-12-18 12:00:00 request handled path=/api/v1/items status=200 ms=12\n";
    let data: String = line.repeat(WORKLOAD_BYTES / line.len());
    assert!(std::fs::write(&file, data).is_ok());
    let (secs, longest) = flood(&format!("cat '{}'", file.display()));
    println!(
        "pty cat 50MB: {secs:.2}s = {:.1} MB/s, longest frame {longest:.2} ms",
        50.0 / secs
    );
}
