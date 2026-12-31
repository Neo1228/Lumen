//! What agents may send each other, and how it is put before the next one.

#![allow(clippy::expect_used, reason = "test assertions and fixtures")]

use lumen_common::testutil::TestDir;
use lumen_orchestration::model::MessageKind;
#[cfg(unix)]
use lumen_orchestration::{AgentConfig, OrchestrationConfig, decompose_with_agent};
use lumen_orchestration::{Orchestrator, Outgoing, TaskSpec, open_questions};

fn spec(id: &str, deps: &[&str]) -> TaskSpec {
    TaskSpec {
        id: id.to_owned(),
        title: id.to_owned(),
        prompt: id.to_owned(),
        deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
        agent: String::new(),
        gates: Vec::new(),
        max_retries: None,
        timeout_secs: None,
    }
}

fn run(tag: &str) -> (TestDir, Orchestrator, String) {
    let dir = TestDir::new(tag);
    let mut orch = Orchestrator::open(&dir.join("data"));
    let tasks = vec![spec("a", &[]), spec("b", &["a"]), spec("c", &[])];
    let id = orch
        .start_with_specs("goal", None, None, tasks, dir.to_path_buf())
        .expect("run")
        .meta
        .id;
    (dir, orch, id)
}

fn mail<'a>(from: &'a str, to: &'a str, body: &'a str) -> Outgoing<'a> {
    Outgoing {
        from,
        to,
        subject: "note",
        body,
        ..Outgoing::default()
    }
}

#[test]
fn a_worker_writes_to_the_coordinator_and_its_neighbours_within_limits() {
    let (_dir, mut orch, id) = run("limits");
    assert!(orch.post(&id, mail("a", "b", "down")).is_ok());
    assert!(orch.post(&id, mail("b", "a", "up")).is_ok());
    for stranger in ["c", "*"] {
        assert!(orch.post(&id, mail("a", stranger, "hello")).is_err());
    }
    let large = "x".repeat(16 * 1024 + 1);
    assert!(orch.post(&id, mail("coordinator", "a", &large)).is_err());
    let kept = "x".repeat(16 * 1024);
    let message = orch
        .post(&id, mail("coordinator", "a", &kept))
        .expect("fits");
    assert_eq!(message.body.len(), kept.len());

    // `a` has sent one; nineteen more are allowed.
    for number in 0..19 {
        let body = number.to_string();
        orch.post(&id, mail("a", "coordinator", &body))
            .expect("send");
    }
    let refused = orch.post(&id, mail("a", "coordinator", "one more"));
    assert!(refused.is_err(), "{refused:?}");
}

#[test]
fn a_repeat_is_kept_and_delivered_to_nobody_and_a_key_sends_once() {
    let (_dir, mut orch, id) = run("repeats");
    let first = orch.post(&id, mail("a", "b", "same")).expect("first");
    let again = orch.post(&id, mail("a", "b", "same")).expect("again");
    assert!(again.repeat && !again.delivered);
    let found = orch.inbox(&id, "b", true).expect("inbox");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].id, first.id);

    let keyed = Outgoing {
        key: Some("k-1"),
        ..mail("coordinator", "a", "once")
    };
    let one = orch.post(&id, keyed).expect("keyed");
    let two = orch.post(&id, keyed).expect("keyed again");
    assert_eq!(one, two);
}

#[test]
fn a_question_needs_a_person_until_something_replies_to_it() {
    let (_dir, mut orch, id) = run("questions");
    let asked = orch
        .post(
            &id,
            Outgoing {
                kind: MessageKind::Question,
                ..mail("a", "coordinator", "which?")
            },
        )
        .expect("ask");
    let open = |orch: &Orchestrator| open_questions(&orch.run(&id).expect("run")).len();
    assert_eq!(open(&orch), 1);
    let unknown = Outgoing {
        reply_to: Some("m999"),
        ..mail("coordinator", "a", "that one")
    };
    assert!(orch.post(&id, unknown).is_err());
    let reply = Outgoing {
        reply_to: Some(&asked.id),
        ..mail("coordinator", "a", "that one")
    };
    orch.post(&id, reply).expect("reply");
    assert_eq!(open(&orch), 0);
}

#[cfg(unix)]
#[test]
fn a_plan_that_cannot_be_used_is_asked_for_once_more_with_the_reason() {
    let dir = TestDir::new("plan-retry");
    let asked = dir.join("asked");
    let script = format!(
        "printf '%s\\n---\\n' \"$LUMEN_PROMPT\" >> '{log}'; \
         if [ -f '{log}.once' ]; then \
         echo '{{\"tasks\":[{{\"id\":\"a\",\"prompt\":\"p\"}}]}}'; \
         else touch '{log}.once'; echo '{{\"tasks\":[{{\"id\":\"a\",\"prompt\":\"p\",\"deps\":[\"x\"]}}]}}'; fi",
        log = asked.display()
    );
    let config = OrchestrationConfig {
        coordinator_agent: AgentConfig {
            program: "sh".to_owned(),
            args: vec!["-c".to_owned(), script],
        },
        ..OrchestrationConfig::default()
    };
    let tasks = decompose_with_agent(&config, "goal", Some(&dir), "r1").expect("plan");
    assert_eq!(tasks.len(), 1);
    let prompts = std::fs::read_to_string(&asked).expect("prompts");
    assert_eq!(prompts.matches("\n---\n").count(), 2, "{prompts}");
    assert!(prompts.contains("was refused:"), "{prompts}");
}
