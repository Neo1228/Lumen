//! The run log on disk: format 1 logs, the one-time change to format 2, torn and newer records,
//! pruning and the size caps.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use std::path::{Path, PathBuf};

use lumen_common::testutil::TestDir;
use lumen_orchestration::model::{Event, MessageKind, RUN_FORMAT, Run, Task, TaskSpec, TaskState};
use lumen_orchestration::{OrchestrationError, Orchestrator, Store};

const MIB: usize = 1024 * 1024;

/// Logs written by the format 1 store, with the state each replayed to then.
const FIXTURES: [&str; 4] = ["finished", "running", "waiting", "compacted"];

fn fixture(name: &str, file: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/format1")
        .join(name)
        .join(file);
    std::fs::read(path).expect("fixture")
}

/// Put the fixture log into a store; returns the run's folder and the state it replayed to.
fn install(dir: &Path, name: &str) -> (Store, String, PathBuf, Run) {
    let store = Store::new(dir);
    let id = format!("r-{name}");
    let folder = store.run_dir(&id).expect("folder");
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(folder.join("events.jsonl"), fixture(name, "events.jsonl")).expect("log");
    let state = serde_json::from_slice(&fixture(name, "state.json")).expect("state");
    (store, id, folder, state)
}

/// What any change of a run does first, writing nothing of its own.
fn touch(store: &Store, id: &str) -> Result<(), OrchestrationError> {
    store.with_lock(|store| store.append_events(id, &[]))
}

fn spec(id: &str) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: Vec::new(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn new_run(dir: &Path) -> (Orchestrator, String) {
    let mut orch = Orchestrator::open(dir);
    let run = orch
        .start_with_specs("goal", None, None, vec![spec("a")], dir.to_path_buf())
        .expect("run");
    (orch, run.meta.id)
}

fn append(store: &Store, id: &str, event: Event) -> Result<(), OrchestrationError> {
    store.with_lock(|store| store.append_event(id, &event))
}

fn grow(store: &Store, id: &str, task: &str, bytes: usize) {
    let mut task: Task = store
        .load_run(id)
        .expect("run")
        .task(task)
        .expect("task")
        .clone();
    task.prompt = "p".repeat(bytes);
    append(store, id, Event::TaskUpdated { task }).expect("grow");
}

#[test]
fn format_1_logs_replay_to_the_same_state_and_convert_once() {
    for name in FIXTURES {
        let dir = TestDir::new("format1");
        let (store, id, folder, state) = install(&dir, name);
        assert_eq!(store.load_run(&id).expect("replay"), state, "{name}");
        assert!(
            !folder.join("events.v2.jsonl").exists(),
            "reading converts nothing"
        );
        assert_eq!(
            store.list_run_ids().expect("list"),
            std::slice::from_ref(&id)
        );

        touch(&store, &id).expect("convert");
        assert!(!folder.join("events.jsonl").exists(), "{name}");
        assert_eq!(
            std::fs::read(folder.join("events.v1.jsonl")).expect("kept"),
            fixture(name, "events.jsonl")
        );
        let mut expected = state;
        expected.meta.format = RUN_FORMAT;
        assert_eq!(store.load_run(&id).expect("converted"), expected, "{name}");
        assert_eq!(store.list_run_ids().expect("list"), [id]);
    }
}

#[test]
fn a_conversion_cut_between_its_two_steps_is_finished_later() {
    for name in FIXTURES {
        let dir = TestDir::new("format-cut");
        let (store, id, folder, state) = install(&dir, name);
        touch(&store, &id).expect("convert");
        // The new log was written; the old one was never renamed.
        std::fs::copy(folder.join("events.v1.jsonl"), folder.join("events.jsonl")).expect("copy");
        std::fs::remove_file(folder.join("events.v1.jsonl")).expect("remove");
        let at = state.updated_at + 7;
        let spent = Event::Spent { micro_usd: 3, at };
        let mut expected = state;
        expected.meta.format = RUN_FORMAT;
        assert_eq!(store.load_run(&id).expect("new log wins"), expected);
        append(&store, &id, spent).expect("append");
        expected.spent = 3;
        expected.updated_at = at;
        assert_eq!(store.load_run(&id).expect("replay"), expected, "{name}");
        assert!(!folder.join("events.jsonl").exists(), "{name}");
        assert!(folder.join("events.v1.jsonl").exists(), "{name}");
    }
}

#[test]
fn a_log_cut_anywhere_in_its_last_record_replays_without_it() {
    for name in FIXTURES {
        let log = fixture(name, "events.jsonl");
        let start = log[..log.len() - 1]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .expect("two records")
            + 1;
        let dir = TestDir::new("torn");
        let (store, id, folder, after) = install(&dir, name);
        let path = folder.join("events.jsonl");
        std::fs::write(&path, &log[..start]).expect("cut");
        let before = store.load_run(&id).expect("before");
        for cut in start..log.len() {
            // A rewritten file, as after a crash: no cached replay applies.
            std::fs::remove_file(&path).expect("remove");
            std::fs::write(&path, &log[..cut]).expect("cut");
            let run = store.load_run(&id).expect("replay");
            assert_eq!(run, before, "{name} cut at {cut}");
        }
        std::fs::write(&path, &log).expect("whole");
        assert_eq!(store.load_run(&id).expect("replay"), after);
        // A torn record is dropped by the conversion, and is not taken for a newer one.
        std::fs::write(&path, &log[..log.len() - 2]).expect("cut");
        append(
            &store,
            &id,
            Event::Spent {
                micro_usd: 1,
                at: 9,
            },
        )
        .expect("convert");
        // The next writer does not glue its record onto a torn one.
        let path = folder.join("events.v2.jsonl");
        let converted = std::fs::read(&path).expect("log");
        std::fs::write(&path, &converted[..converted.len() - 2]).expect("cut");
        append(
            &store,
            &id,
            Event::Spent {
                micro_usd: 2,
                at: 9,
            },
        )
        .expect("append");
        let run = store.load_run(&id).expect("replay");
        assert!(!run.read_only, "{name}");
        assert_eq!((run.spent, &run.tasks), (2, &before.tasks));
    }
}

#[test]
fn a_record_of_a_newer_lumen_makes_the_run_read_only() {
    for line in [
        r#"{"event":"a_newer_event","x":1}"#,
        r#"{"event":"task_updated","task":{"id":"a","title":"a","prompt":"a","state":"parked"}}"#,
    ] {
        let dir = TestDir::new("newer");
        let (mut orch, id) = new_run(&dir);
        let path = orch.store().events_path(&id).expect("path");
        let mut log = std::fs::read_to_string(&path).expect("log");
        log.push_str(line);
        log.push('\n');
        std::fs::write(&path, &log).expect("write");

        let run = orch.run(&id).expect("still loads");
        assert!(run.read_only);
        assert_eq!(run.tasks[0].state, TaskState::Ready);
        let refused = [
            orch.tick(&id).map(drop),
            orch.cancel(&id, None).map(drop),
            orch.recover(&id).map(drop),
            orch.send(&id, "coordinator", "a", MessageKind::Note, "s", "b", None)
                .map(drop),
        ];
        for result in refused {
            assert!(
                matches!(result, Err(OrchestrationError::Newer(_))),
                "{result:?}"
            );
        }
        assert_eq!(orch.poll(&id).expect("poll").tasks.len(), 1);
        assert_eq!(std::fs::read_to_string(&path).expect("log"), log);
    }
}

#[test]
fn a_newer_format_1_run_is_not_converted() {
    let dir = TestDir::new("newer-v1");
    let (store, id, folder, _) = install(&dir, "running");
    let path = folder.join("events.jsonl");
    let mut log = std::fs::read(&path).expect("log");
    log.extend_from_slice(b"{\"event\":\"a_newer_event\"}\n");
    std::fs::write(&path, &log).expect("write");
    assert!(matches!(
        touch(&store, &id),
        Err(OrchestrationError::Newer(_))
    ));
    assert_eq!(std::fs::read(&path).expect("log"), log);
    assert!(!folder.join("events.v2.jsonl").exists());
}

#[test]
fn compaction_drops_read_messages_and_their_ids_never_come_back() {
    let dir = TestDir::new("prune");
    let (mut orch, id) = new_run(&dir);
    let send = |orch: &mut Orchestrator, to: &str| {
        orch.send(&id, "coordinator", to, MessageKind::Note, "s", "b", None)
            .expect("send")
            .id
    };
    assert_eq!(send(&mut orch, "a"), "m1");
    assert_eq!(send(&mut orch, "*"), "m2");
    orch.inbox(&id, "a", false).expect("read");
    assert_eq!(send(&mut orch, "a"), "m3");
    assert_eq!(send(&mut orch, "a"), "m4");
    orch.inbox(&id, "a", false).expect("read all");
    let store = Store::new(&dir);
    append(
        &store,
        &id,
        Event::Spent {
            micro_usd: 40,
            at: 2,
        },
    )
    .expect("spent");
    append(
        &store,
        &id,
        Event::Spent {
            micro_usd: 2,
            at: 3,
        },
    )
    .expect("spent");
    grow(&store, &id, "a", 5 * MIB);
    grow(&store, &id, "a", 5 * MIB);
    let run = store.load_run(&id).expect("run");
    let ids: Vec<&str> = run
        .messages
        .iter()
        .map(|message| message.id.as_str())
        .collect();
    assert_eq!(ids, ["m4"], "the newest stays, read or not");
    assert!(run.mailbox_reads.values().all(Vec::is_empty), "{run:?}");
    assert_eq!(run.spent, 42);
    assert_eq!(send(&mut orch, "*"), "m5");
    assert_eq!(orch.inbox(&id, "a", true).expect("peek").len(), 2);
}

#[test]
fn a_full_log_takes_results_and_cancellations_but_no_new_agent_or_mail() {
    let dir = TestDir::new("full");
    let (mut orch, id) = new_run(&dir);
    let store = Store::new(&dir);
    // A cancelled task holds the bulk: it cannot be pruned and is not written again.
    orch.add_task(&id, spec("big")).expect("add");
    orch.cancel(&id, Some("big")).expect("cancel");
    grow(&store, &id, "big", 9 * MIB);
    let mail = orch.send(&id, "coordinator", "a", MessageKind::Note, "s", "b", None);
    assert!(matches!(mail, Err(OrchestrationError::Full(_))), "{mail:?}");
    let tick = orch.tick(&id);
    assert!(matches!(tick, Err(OrchestrationError::Full(_))), "{tick:?}");
    let run = store.load_run(&id).expect("run");
    let task = run.task("a").expect("task");
    assert_eq!((task.state, task.dispatches.len()), (TaskState::Ready, 0));
    assert!(
        task.error
            .as_deref()
            .is_some_and(|why| why.contains("full"))
    );
    let cancelled = orch.cancel(&id, None).expect("cancel is still recorded");
    assert_eq!(
        cancelled.task("a").expect("task").state,
        TaskState::Cancelled
    );
    // Past twice the cap nothing is written.
    let mut task = cancelled.task("a").expect("task").clone();
    task.prompt = "q".repeat(8 * MIB);
    let refused = append(&store, &id, Event::TaskUpdated { task });
    assert!(
        matches!(refused, Err(OrchestrationError::Full(_))),
        "{refused:?}"
    );
}
