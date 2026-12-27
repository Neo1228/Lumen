//! Re-reads against every way earlier content can leave the context, the stop for a loop that
//! only re-reads, and what the shortening saves against a fake model server.

use std::fs;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use super::{CLEAR_STOP, ReadGuard, STALL_STOP};
use crate::native::context::{CLEARED, Limits, result_slots, trim_after_overflow};
use crate::native::subagent_tests::{Answer, request, run, serve, workspace};
use crate::types::{HarnessMode, ProviderError};

/// Room for everything: nothing is cleared.
const AMPLE: usize = 1_000_000;
/// A window a few file reads fill.
const TIGHT: usize = 4_000;

#[derive(Default)]
struct Loop {
    guard: ReadGuard,
    messages: Vec<Value>,
}

impl Loop {
    fn call(&mut self, name: &str, args: &Value, result: &str) -> usize {
        self.messages
            .push(json!({"role": "tool", "tool_call_id": "c", "content": result}));
        self.guard.note(name, &args.to_string(), result, false);
        self.messages.len() - 1
    }

    fn read(&mut self, path: &str, body: &str) -> usize {
        self.call("read_file", &json!({"path": path}), body)
    }

    fn send(&mut self, budget: usize) -> Result<usize, ProviderError> {
        self.guard
            .trim(&mut self.messages, 0, Limits::for_budget(budget))
    }

    fn text(&self, at: usize) -> &str {
        self.messages[at]["content"].as_str().unwrap_or_default()
    }
}

fn file(tag: &str, lines: usize) -> String {
    (0..lines)
        .map(|line| format!("{tag} line {line} of the file\n"))
        .collect()
}

#[test]
fn an_unchanged_file_is_a_note_and_a_changed_one_its_changed_regions() {
    let before = file("a", 100);
    let after = before.replace("a line 50 of", "a line fifty of");
    let mut session = Loop::default();
    let first = session.read("a.rs", &before);
    session.send(AMPLE).unwrap();
    let second = session.read("a.rs", &before);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(first), before);
    assert!(session.text(second).starts_with("[unchanged: a.rs"));
    let third = session.read("a.rs", &after);
    session.send(AMPLE).unwrap();
    let diff = session.text(third).to_owned();
    assert!(diff.starts_with("[a.rs changed since"), "{diff}");
    assert!(diff.contains("\n-a line 50 of the file\n+a line fifty of the file\n"));
    assert!(diff.len() < after.len() / 2);
    let fourth = session.read("a.rs", &after);
    session.send(AMPLE).unwrap();
    assert!(session.text(fourth).starts_with("[unchanged: a.rs"));
}

#[test]
fn another_range_a_rewrite_or_new_line_endings_are_sent_whole() {
    let body = file("a", 100);
    let mut session = Loop::default();
    session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    let ranged = session.call("read_file", &json!({"path": "a.rs", "offset": 1}), &body);
    let limited = session.call("read_file", &json!({"path": "a.rs", "limit": 500}), &body);
    let rewrite = file("b", 100);
    let rewritten = session.read("a.rs", &rewrite);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(ranged), body);
    assert_eq!(session.text(limited), body);
    assert_eq!(session.text(rewritten), rewrite);
    let windows = rewrite.replace('\n', "\r\n");
    let endings = session.read("a.rs", &windows);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(endings), windows);
}

#[test]
fn content_that_left_the_transcript_is_sent_again() {
    let body = file("a", 100);
    let mut session = Loop::default();
    let first = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    // Masked or compacted by someone else: the earlier result no longer holds the file.
    session.messages[first]["content"] = json!("summary of earlier work");
    let again = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(again), body);
    // Rewound: the result is gone altogether.
    session.messages.truncate(first);
    let rewound = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(rewound), body);
    // A new request, a compacted chat or a subagent starts its own guard.
    let mut next = Loop {
        messages: session.messages.clone(),
        ..Loop::default()
    };
    let fresh = next.read("a.rs", &body);
    next.send(AMPLE).unwrap();
    assert_eq!(next.text(fresh), body);
}

#[test]
fn a_cleared_read_is_read_again_in_full() {
    let body = file("a", 100);
    let mut session = Loop::default();
    let first = session.read("a.rs", &body);
    session.send(TIGHT).unwrap();
    for other in ["b", "c", "d", "e", "f"] {
        session.read(other, &file(other, 100));
        session.send(TIGHT).unwrap();
    }
    assert!(session.text(first).starts_with(CLEARED));
    let again = session.read("a.rs", &body);
    session.send(TIGHT).unwrap();
    assert_eq!(session.text(again), body);
}

/// The clearing that runs just before a request may remove what a note points at.
#[test]
fn a_note_never_outlives_what_it_points_at() {
    let body = file("a", 100);
    // Not sent yet: the note gets the file back.
    let mut session = Loop::default();
    let first = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    for other in ["b", "c", "d", "e", "f"] {
        session.read(other, &file(other, 100));
    }
    let again = session.read("a.rs", &body);
    session.send(TIGHT).unwrap();
    assert!(session.text(first).starts_with(CLEARED));
    assert_eq!(session.text(again), body);
    // Sent before: an older note is cleared like any old result.
    let mut session = Loop::default();
    let first = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    let note = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    assert!(session.text(note).starts_with("[unchanged"));
    for other in ["b", "c", "d", "e", "f"] {
        session.read(other, &file(other, 100));
    }
    session.send(TIGHT).unwrap();
    assert!(session.text(first).starts_with(CLEARED));
    assert_eq!(session.text(note), CLEARED);
    let third = session.read("a.rs", &body);
    session.send(TIGHT).unwrap();
    assert_eq!(session.text(third), body);
}

#[test]
fn an_overflow_cut_leaves_no_note_without_its_file() {
    let body = file("a", 100);
    let mut session = Loop::default();
    let first = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    let note = session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    assert!(trim_after_overflow(&mut session.messages));
    session.send(AMPLE).unwrap();
    assert!(session.text(first).starts_with(CLEARED));
    assert_eq!(session.text(note), body, "the newest result stays whole");
}

#[test]
fn changes_are_dropped_with_their_base_and_do_not_pile_up() {
    let mut session = Loop::default();
    let mut body = file("a", 100);
    session.read("a.rs", &body);
    session.send(AMPLE).unwrap();
    let mut answers = Vec::new();
    for round in 0..5 {
        body = body.replace(
            &format!("a line {round} of"),
            &format!("a line {round} now of"),
        );
        let at = session.read("a.rs", &body);
        session.send(AMPLE).unwrap();
        answers.push(session.text(at).to_owned());
    }
    assert!(
        answers[..4]
            .iter()
            .all(|text| text.starts_with("[a.rs changed"))
    );
    assert_eq!(
        answers[4], body,
        "a long chain starts over with the whole file"
    );
    // With the base of a chain gone, its changes alone do not describe the file.
    let mut session = Loop::default();
    let first = session.read("a.rs", &file("a", 100));
    session.send(AMPLE).unwrap();
    session.messages[first]["content"] = json!(CLEARED);
    let changed = file("a", 100).replace("a line 9 of", "a line nine of");
    let at = session.read("a.rs", &changed);
    session.send(AMPLE).unwrap();
    assert_eq!(session.text(at), changed);
}

#[test]
fn every_wire_shape_is_shortened() {
    let body = file("a", 100);
    let shapes: [fn(&str) -> Value; 2] = [
        |text| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": text}]}),
        |text| json!({"role": "user", "parts": [{"functionResponse": {"response": {"result": text}}}]}),
    ];
    for shape in shapes {
        let mut guard = ReadGuard::default();
        let mut messages = Vec::new();
        for _ in 0..2 {
            messages.push(shape(&body));
            guard.note("read_file", r#"{"path":"a.rs"}"#, &body, false);
            guard
                .trim(&mut messages, 0, Limits::for_budget(AMPLE))
                .unwrap();
        }
        let texts: Vec<String> = result_slots(&mut messages)
            .iter()
            .map(|slot| slot.as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(texts[0], body);
        assert!(texts[1].starts_with("[unchanged"), "{}", texts[1]);
    }
}

#[test]
fn reading_the_same_thing_over_and_over_ends_the_turn() {
    let body = file("a", 100);
    let mut session = Loop::default();
    session.read("a.rs", &body);
    for _ in 0..STALL_STOP {
        session.send(AMPLE).unwrap();
        session.read("a.rs", &body);
    }
    assert!(
        session
            .text(session.messages.len() - 2)
            .contains("returned nothing new")
    );
    let error = session.send(AMPLE).unwrap_err().to_string();
    assert!(error.contains("without learning anything new"), "{error}");
}

#[test]
fn progress_between_reads_keeps_the_turn_going() {
    let body = file("a", 100);
    let mut session = Loop::default();
    for step in 0..STALL_STOP * 3 {
        session.read("a.rs", &body);
        // A new command result is news; the same one repeated is not held against the loop.
        session.call(
            "run_command",
            &json!({"command": "check"}),
            &format!("run {step}"),
        );
        session.call("run_command", &json!({"command": "true"}), "ok");
        session.send(AMPLE).unwrap();
    }
}

#[test]
fn clearing_again_and_again_without_news_ends_the_turn() {
    let mut session = Loop::default();
    let files: Vec<String> = ["a", "b", "c", "d"].map(|tag| file(tag, 160)).into();
    let mut stopped = None;
    for step in 0..40 {
        let which = step % files.len();
        session.read(&which.to_string(), &files[which]);
        if let Err(error) = session.send(TIGHT) {
            stopped = Some((step, error.to_string()));
            break;
        }
    }
    // Sooner than the plain re-read count would have stopped it.
    let (step, error) = stopped.unwrap();
    assert!(step < files.len() + STALL_STOP, "{step}");
    assert!(
        error.contains(&format!("cleared {CLEAR_STOP} times")),
        "{error}"
    );
}

fn read_call(path: &str) -> Answer {
    Answer::Calls(vec![("read_file", json!({"path": path}))])
}

/// Three reads of one file, a one-line edit, a fourth read; `paths` names the file each time.
/// Returns the tool-result characters of every request, summed, and the last request's results.
fn four_reads(paths: [&'static str; 4]) -> (usize, Vec<String>) {
    let root = workspace("reread-saving");
    let target = root.join("big.txt");
    let body = file("big", 200);
    fs::write(&target, &body).unwrap();
    let sent = Arc::new(Mutex::new((0, Vec::new())));
    let record = Arc::clone(&sent);
    let base = serve(move |seen| {
        let mut record = record.lock().unwrap_or_else(PoisonError::into_inner);
        record.0 += seen.results.iter().map(String::len).sum::<usize>();
        record.1.clone_from(&seen.results);
        let done = seen.results.len();
        if done == 3 {
            fs::write(
                &target,
                body.replace("big line 90 of", "big line ninety of"),
            )
            .unwrap();
        }
        paths
            .get(done)
            .map_or_else(|| Answer::Say("done".into()), |path| read_call(path))
    });
    let (seen, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(seen.done, "done");
    sent.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[test]
fn re_reading_saves_input_on_the_wire() {
    let (short, results) = four_reads(["big.txt"; 4]);
    // Another spelling of the path is another read, so nothing is shortened.
    let (full, whole) = four_reads(["big.txt", "./big.txt", "././big.txt", "./././big.txt"]);
    assert_eq!(results[0], whole[0]);
    assert!(results[1].starts_with("[unchanged"), "{}", results[1]);
    assert!(results[2].starts_with("[unchanged"), "{}", results[2]);
    assert!(results[3].contains("+big line ninety of"), "{}", results[3]);
    println!(
        "tool results sent over four reads: {full} characters whole, {short} shortened \
         (about {} tokens saved)",
        (full - short) / 4
    );
    assert!(short * 2 < full, "{short} {full}");
}

#[test]
fn a_subagent_reads_the_whole_file_its_parent_has_read() {
    let root = workspace("reread-subagent");
    let body = file("a", 100);
    fs::write(root.join("a.txt"), &body).unwrap();
    let child = Arc::new(Mutex::new(String::new()));
    let record = Arc::clone(&child);
    let base = serve(move |seen| match (seen.task.as_str(), seen.results.len()) {
        ("go", 0) => read_call("a.txt"),
        ("go", 1) => Answer::Calls(vec![("task", json!({"role": "scout", "prompt": "look"}))]),
        ("look", 0) => read_call("a.txt"),
        ("look", _) => {
            record
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone_from(&seen.results[0]);
            Answer::Say("seen".into())
        }
        _ => Answer::Say("done".into()),
    });
    let (_, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(*child.lock().unwrap_or_else(PoisonError::into_inner), body);
}

#[test]
fn the_next_turn_reads_the_whole_file_again() {
    let root = workspace("reread-turn");
    let body = file("a", 100);
    fs::write(root.join("a.txt"), &body).unwrap();
    let results = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&results);
    let base = serve(move |seen| {
        if seen.results.is_empty() {
            return read_call("a.txt");
        }
        record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(seen.results[0].clone());
        Answer::Say("done".into())
    });
    for _ in 0..2 {
        let (_, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
        assert!(result.is_ok(), "{result:?}");
    }
    let results = results.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(*results, [body.clone(), body]);
}

#[test]
fn a_model_that_only_re_reads_is_stopped_with_a_reason() {
    let root = workspace("reread-stall");
    fs::write(root.join("a.txt"), file("a", 100)).unwrap();
    let asked = Arc::new(Mutex::new(0));
    let count = Arc::clone(&asked);
    let base = serve(move |_| {
        *count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        read_call("a.txt")
    });
    let (_, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    let error = result.unwrap_err().to_string();
    assert!(error.contains("without learning anything new"), "{error}");
    assert_eq!(
        *asked.lock().unwrap_or_else(PoisonError::into_inner),
        STALL_STOP + 1
    );
}
