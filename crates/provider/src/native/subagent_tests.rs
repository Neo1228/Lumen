//! Several `task` calls of one model message against a fake model server that answers every
//! connection on its own thread, so subagents really are in flight together.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, http, read_http_request};
use serde_json::{Value, json};

use super::send_native;
use crate::types::{
    AgentSession, ApprovalDecision, ApprovalHook, ChatEvent, ChatMessage, ChatRequest, HarnessMode,
    ProviderError, Role, ToolActivity, auto_approve_hook,
};

/// Longest any step of a test waits before it gives up and fails an assertion.
const PATIENCE: Duration = Duration::from_secs(20);

/// What the fake model sees of one request.
pub(super) struct Seen {
    /// The first user message: `go` for the parent, the task prompt for a subagent.
    pub(super) task: String,
    /// The model the request asked for.
    pub(super) model: String,
    /// The tool results so far, oldest first.
    pub(super) results: Vec<String>,
    /// The newest user message.
    #[cfg(unix)]
    pub(super) last_user: String,
}

pub(super) enum Answer {
    Say(String),
    Calls(Vec<(&'static str, Value)>),
    Status(u16, &'static str),
    /// Never answer; the connection stays open until the client drops it.
    Hang,
}

fn task_call(role: &str, prompt: &str) -> (&'static str, Value) {
    ("task", json!({"role": role, "prompt": prompt}))
}

fn reply(answer: &Answer) -> Option<String> {
    let (status, body) = match answer {
        Answer::Say(text) => (200, json!({"choices": [{"message": {"content": text}}]})),
        Answer::Calls(calls) => {
            let calls: Vec<Value> = calls
                .iter()
                .enumerate()
                .map(|(index, (name, args))| {
                    json!({"id": format!("call_{index}"), "type": "function",
                           "function": {"name": name, "arguments": args.to_string()}})
                })
                .collect();
            (
                200,
                json!({"choices": [{"message": {"content": "", "tool_calls": calls}}]}),
            )
        }
        Answer::Status(status, message) => (*status, json!({"error": {"message": message}})),
        Answer::Hang => return None,
    };
    let mut body = body;
    if status == 200 {
        body["usage"] = json!({"prompt_tokens": 10, "completion_tokens": 2});
    }
    Some(http::http_reply(
        &format!("{status} X"),
        "application/json",
        &[("retry-after", "0")],
        &body.to_string(),
    ))
}

pub(super) fn serve(model: impl Fn(&Seen) -> Answer + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let model = Arc::new(model);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let model = Arc::clone(&model);
            std::thread::spawn(move || {
                let request = read_http_request(&mut stream);
                let (_, body) = http::split_http_request(&request);
                let Ok(body) = serde_json::from_slice::<Value>(body) else {
                    return;
                };
                let messages = body["messages"].as_array().cloned().unwrap_or_default();
                let text = |message: &Value| message["content"].as_str().unwrap_or("").to_owned();
                let seen = Seen {
                    model: body["model"].as_str().unwrap_or_default().to_owned(),
                    task: messages
                        .iter()
                        .find(|message| message["role"] == "user")
                        .map(text)
                        .unwrap_or_default(),
                    #[cfg(unix)]
                    last_user: messages
                        .iter()
                        .rev()
                        .find(|message| message["role"] == "user")
                        .map(text)
                        .unwrap_or_default(),
                    results: messages
                        .iter()
                        .filter(|message| message["role"] == "tool")
                        .map(text)
                        .collect(),
                };
                match reply(&model(&seen)) {
                    Some(reply) => {
                        let _ = stream.write_all(reply.as_bytes());
                    }
                    None => std::thread::sleep(PATIENCE),
                }
            });
        }
    });
    base
}

/// Holds each caller until `parties` of them wait, or patience runs out.
#[derive(Default)]
struct Meet {
    arrived: Mutex<usize>,
    changed: Condvar,
}

impl Meet {
    fn wait(&self, parties: usize) -> bool {
        let mut arrived = self.arrived.lock().unwrap_or_else(PoisonError::into_inner);
        *arrived += 1;
        self.changed.notify_all();
        let (_guard, timeout) = self
            .changed
            .wait_timeout_while(arrived, PATIENCE, |arrived| *arrived < parties)
            .unwrap_or_else(PoisonError::into_inner);
        !timeout.timed_out()
    }
}

#[derive(Default)]
pub(super) struct Run {
    rows: Vec<ToolActivity>,
    usage: (u64, u64),
    /// Models named by routed usage.
    routed: Vec<String>,
    changed: Vec<String>,
    pub(super) done: String,
}

impl Run {
    /// The last state of each row, by id.
    fn last(&self) -> BTreeMap<&str, &ToolActivity> {
        self.rows.iter().map(|row| (row.id.as_str(), row)).collect()
    }

    fn statuses(&self, name: &str) -> Vec<String> {
        self.last()
            .values()
            .filter(|row| row.name == name)
            .map(|row| row.status.to_string())
            .collect()
    }
}

pub(super) fn workspace(tag: &str) -> TestDir {
    TestDir::with_prefix("lumen-subagents", tag).canonical()
}

pub(super) fn request(root: &TestDir, mode: HarnessMode) -> ChatRequest {
    ChatRequest {
        provider: "lumen-native".into(),
        mode,
        cwd: root.to_path_buf(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "go".into(),
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        approval: Some(auto_approve_hook()),
        ..ChatRequest::for_test()
    }
}

pub(super) fn run(
    base: &str,
    request: &ChatRequest,
    mut watch: impl FnMut(&ToolActivity),
) -> (Run, Result<(), ProviderError>) {
    let agent = lumen_common::net_tls::agent(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build(),
    );
    let mut seen = Run::default();
    let result = send_native(&agent, base, "k", request, &mut |event| match event {
        ChatEvent::Tool(row) => {
            watch(&row);
            seen.rows.push(row);
        }
        ChatEvent::Usage {
            input_tokens,
            output_tokens,
            ..
        } => {
            seen.usage.0 += input_tokens;
            seen.usage.1 += output_tokens;
        }
        ChatEvent::RoutedUsage { model, .. } => seen.routed.push(model),
        ChatEvent::FileChange(change) => seen.changed.push(change.path),
        ChatEvent::Done { text } => seen.done = text,
        _ => {}
    });
    (seen, result)
}

/// The parent delegates `tasks`, then reports the results it got back, in order.
fn delegate(seen: &Seen, tasks: &[(&str, &str)]) -> Option<Answer> {
    (seen.task == "go").then(|| {
        if seen.results.is_empty() {
            Answer::Calls(
                tasks
                    .iter()
                    .map(|(role, prompt)| task_call(role, prompt))
                    .collect(),
            )
        } else {
            Answer::Say(seen.results.join("|"))
        }
    })
}

#[test]
fn subagents_of_one_message_overlap_and_answer_in_call_order() {
    let root = workspace("overlap");
    let meet = Meet::default();
    let base = serve(move |seen| {
        if let Some(answer) = delegate(seen, &[("scout", "a"), ("scout", "b"), ("scout", "c")]) {
            return answer;
        }
        // All three must be waiting on the model at once; then the first call answers last.
        if !meet.wait(3) {
            return Answer::Say("alone".into());
        }
        std::thread::sleep(match seen.task.as_str() {
            "a" => Duration::from_millis(300),
            "b" => Duration::from_millis(150),
            _ => Duration::ZERO,
        });
        Answer::Say(format!("report {}", seen.task))
    });
    let mut finished = Vec::new();
    let (seen, result) = run(&base, &request(&root, HarnessMode::Build), |row| {
        if row.name == "task" && row.status != lumen_common::ToolStatus::Running {
            finished.push(row.id.clone());
        }
    });
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(seen.done, "report a|report b|report c");
    assert_eq!(finished, ["task-0.2", "task-0.1", "task-0.0"]);
    // The parent's two turns and one turn of each subagent, counted once.
    assert_eq!(seen.usage, (50, 10));
    let last = seen.last();
    for call in 0..3 {
        let usage = last[format!("task-0.{call}/usage").as_str()];
        assert_eq!(usage.parent, format!("task-0.{call}"));
        assert!(usage.detail.starts_with("10 2 "), "{}", usage.detail);
    }
}

#[test]
fn no_more_subagents_than_the_cap_are_in_flight() {
    let root = workspace("cap");
    let flying = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (now, peak) = (Arc::clone(&flying), Arc::clone(&most));
    let pairs = Meet::default();
    let base = serve(move |seen| {
        let tasks: Vec<(&str, &str)> = ["1", "2", "3", "4", "5"]
            .into_iter()
            .map(|prompt| ("scout", prompt))
            .collect();
        if let Some(answer) = delegate(seen, &tasks) {
            return answer;
        }
        peak.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        // The first two prove that two run together; the rest only have to stay under the cap.
        if seen.task == "1" || seen.task == "2" {
            pairs.wait(2);
        }
        std::thread::sleep(Duration::from_millis(100));
        now.fetch_sub(1, Ordering::SeqCst);
        Answer::Say(seen.task.clone())
    });
    let mut request = request(&root, HarnessMode::Build);
    request.budget.parallel = 2;
    let (seen, result) = run(&base, &request, |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(seen.done, "1|2|3|4|5");
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

#[test]
fn stopping_the_turn_stops_every_subagent_without_waiting_for_the_model() {
    let root = workspace("cancel");
    let request = request(&root, HarnessMode::Build);
    let cancel = Arc::clone(&request.cancel);
    let meet = Meet::default();
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let base = serve(move |seen| {
        if let Some(answer) = delegate(seen, &[("scout", "a"), ("scout", "b"), ("scout", "c")]) {
            return answer;
        }
        count.fetch_add(1, Ordering::SeqCst);
        if meet.wait(3) {
            cancel.store(true, Ordering::Relaxed);
        }
        Answer::Hang
    });
    let started = Instant::now();
    let (seen, result) = run(&base, &request, |_| {});
    assert!(
        matches!(result, Err(ProviderError::Cancelled)),
        "{result:?}"
    );
    assert!(started.elapsed() < PATIENCE / 2, "{:?}", started.elapsed());
    assert_eq!(seen.statuses("task"), ["error", "error", "error"]);
    assert_eq!(asked.load(Ordering::SeqCst), 3);
}

#[test]
fn one_subagent_can_be_stopped_while_the_others_go_on() {
    let root = workspace("stop-one");
    let mut request = request(&root, HarnessMode::Build);
    let session = Arc::new(AgentSession::new(None));
    request.agent_session = Some(Arc::clone(&session));
    let base = serve(move |seen| {
        if let Some(answer) = delegate(seen, &[("scout", "stuck"), ("scout", "quick")]) {
            return answer;
        }
        if seen.task == "stuck" {
            session.request_stop("task-0.0");
            return Answer::Hang;
        }
        std::thread::sleep(Duration::from_millis(200));
        Answer::Say("quick report".into())
    });
    let (seen, result) = run(&base, &request, |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        seen.done,
        "subagent stopped before it finished|quick report"
    );
    assert_eq!(seen.statuses("task"), ["error", "done"]);
}

#[test]
fn a_failing_subagent_does_not_take_its_siblings_down() {
    let root = workspace("failing");
    let base = serve(|seen| {
        if let Some(answer) = delegate(
            seen,
            &[
                ("scout", "bad"),
                ("pilot", "no such role"),
                ("scout", "good"),
            ],
        ) {
            return answer;
        }
        if seen.task == "bad" {
            return Answer::Status(400, "no such model");
        }
        std::thread::sleep(Duration::from_millis(100));
        Answer::Say("good report".into())
    });
    let (seen, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    assert!(result.is_ok(), "{result:?}");
    let parts: Vec<&str> = seen.done.split('|').collect();
    assert!(parts[0].contains("no such model"), "{}", seen.done);
    assert!(parts[1].contains("unknown task role"), "{}", seen.done);
    assert_eq!(parts[2], "good report");
    assert_eq!(seen.statuses("task"), ["error", "error", "done"]);
}

#[test]
fn a_rate_limited_subagent_waits_and_tries_again() {
    let root = workspace("limit");
    let refused = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&refused);
    let base = serve(move |seen| {
        if let Some(answer) = delegate(seen, &[("scout", "a"), ("scout", "b")]) {
            return answer;
        }
        if seen.task == "a" && count.fetch_add(1, Ordering::SeqCst) == 0 {
            return Answer::Status(429, "slow down");
        }
        Answer::Say(seen.task.clone())
    });
    let (seen, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(seen.done, "a|b");
    assert_eq!(refused.load(Ordering::SeqCst), 2);
}

#[test]
fn each_approval_names_its_subagent_and_answers_only_that_one() {
    let root = workspace("approval");
    let base = serve(|seen| {
        if let Some(answer) = delegate(seen, &[("worker", "one"), ("worker", "two")]) {
            return answer;
        }
        match seen.results.last() {
            None => Answer::Calls(vec![(
                "write_file",
                json!({"path": format!("{}.txt", seen.task), "content": "x"}),
            )]),
            Some(result) => Answer::Say(result.clone()),
        }
    });
    let asked: Arc<Mutex<Vec<(String, String, String)>>> = Arc::default();
    let open = Arc::new(AtomicUsize::new(0));
    let overlapped = Arc::new(AtomicUsize::new(0));
    let (log, waiting, most) = (
        Arc::clone(&asked),
        Arc::clone(&open),
        Arc::clone(&overlapped),
    );
    let hook: ApprovalHook = Arc::new(move |request| {
        most.fetch_max(waiting.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        // Long enough for the sibling to reach its own question meanwhile.
        std::thread::sleep(Duration::from_millis(200));
        waiting.fetch_sub(1, Ordering::SeqCst);
        let who = request.context.subagent.expect("a subagent asked");
        let approve = who.label.contains("worker: one");
        log.lock().unwrap_or_else(PoisonError::into_inner).push((
            who.call,
            who.label,
            request.detail,
        ));
        if approve {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        }
    });
    let mut request = request(&root, HarnessMode::Build);
    request.approval = Some(hook);
    let (seen, result) = run(&base, &request, |_| {});
    assert!(result.is_ok(), "{result:?}");
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    let by_call: HashMap<&str, (&str, &str)> = asked
        .iter()
        .map(|(call, label, detail)| (call.as_str(), (label.as_str(), detail.as_str())))
        .collect();
    assert_eq!(by_call.len(), 2);
    assert_eq!(by_call["task-0.0"].0, "#1 worker: one");
    assert!(by_call["task-0.0"].1.contains("one.txt"));
    assert_eq!(by_call["task-0.1"].0, "#2 worker: two");
    assert!(by_call["task-0.1"].1.contains("two.txt"));
    assert_eq!(
        overlapped.load(Ordering::SeqCst),
        1,
        "one question at a time"
    );
    assert!(root.join("one.txt").exists());
    assert!(!root.join("two.txt").exists());
    assert_eq!(seen.changed, ["one.txt"]);
}

#[test]
fn a_write_over_a_siblings_change_is_refused_until_the_file_is_read_again() {
    let root = workspace("conflict");
    std::fs::write(root.join("shared.txt"), "base\n").expect("seed file");
    let meet = Meet::default();
    let base = serve(move |seen| {
        if let Some(answer) = delegate(seen, &[("worker", "alpha"), ("worker", "beta")]) {
            return answer;
        }
        let read = || Answer::Calls(vec![("read_file", json!({"path": "shared.txt"}))]);
        let write_after = |text: &str| {
            let content = format!("{}\n{}\n", text.trim_end(), seen.task);
            Answer::Calls(vec![(
                "write_file",
                json!({"path": "shared.txt", "content": content}),
            )])
        };
        match seen.results.as_slice() {
            [] => read(),
            // Both have read the same text before either writes.
            [text] => {
                meet.wait(2);
                write_after(text)
            }
            [.., last] if last.contains("refused") => read(),
            [.., before, last] if before.contains("refused") => write_after(last),
            [.., last] => Answer::Say(last.clone()),
        }
    });
    let (seen, result) = run(&base, &request(&root, HarnessMode::Build), |_| {});
    assert!(result.is_ok(), "{result:?}");
    let written = std::fs::read_to_string(root.join("shared.txt")).expect("shared file");
    let mut lines: Vec<&str> = written.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["alpha", "base", "beta"], "no edit was lost");
    let refused: Vec<&ToolActivity> = seen
        .rows
        .iter()
        .filter(|row| row.result.contains("after you last read it"))
        .collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].name, "write_file");
    assert_eq!(seen.changed, ["shared.txt", "shared.txt"]);
}

#[test]
fn subagents_keep_the_parents_permission_mode() {
    let root = workspace("plan");
    let base = serve(|seen| {
        if let Some(answer) = delegate(seen, &[("worker", "a"), ("tester", "b")]) {
            return answer;
        }
        match seen.results.last() {
            None if seen.task == "a" => Answer::Calls(vec![(
                "write_file",
                json!({"path": "no.txt", "content": "x"}),
            )]),
            None => Answer::Calls(vec![("run_command", json!({"command": "echo x > no.txt"}))]),
            Some(result) => Answer::Say(result.clone()),
        }
    });
    let (seen, result) = run(&base, &request(&root, HarnessMode::Plan), |_| {});
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(seen.done.matches("not permitted in Plan mode").count(), 2);
    assert!(!root.join("no.txt").exists());
}

/// The parent delegates one task to `role`; every subagent answers as `child` says for its model.
/// Returns what the turn reported and the models the subagents asked, in order.
fn routed_run(
    role: &'static str,
    child: impl Fn(&str) -> Answer + Send + Sync + 'static,
) -> (Run, Vec<String>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&asked);
    let base = serve(move |seen| {
        delegate(seen, &[(role, "look around")]).unwrap_or_else(|| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(seen.model.clone());
            child(&seen.model)
        })
    });
    let root = workspace("routed");
    let request = request(&root, HarnessMode::Plan);
    let routing = crate::Routing {
        explore_model: "cheap".into(),
        ..Default::default()
    };
    let (seen, result) = crate::routing::scope(routing, || run(&base, &request, |_| {}));
    result.expect("turn");
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
    (seen, asked)
}

#[test]
fn a_scout_runs_on_the_cheaper_model_and_its_usage_is_named() {
    let (seen, asked) = routed_run("scout", |model| Answer::Say(format!("report from {model}")));
    assert_eq!(asked, ["cheap"]);
    assert_eq!(seen.routed, ["cheap"]);
    assert_eq!(seen.done, "report from cheap");
}

#[test]
fn a_failed_cheap_scout_is_redone_once_on_the_turns_model() {
    let (seen, asked) = routed_run("scout", |model| match model {
        "cheap" => Answer::Status(400, "no such model"),
        model => Answer::Say(format!("report from {model}")),
    });
    assert_eq!(asked, ["cheap", "m"]);
    assert!(
        seen.done.contains("cheap could not finish this"),
        "{}",
        seen.done
    );
    assert!(seen.done.ends_with("report from m"), "{}", seen.done);
}

#[test]
fn a_reviewer_stays_on_the_turns_model() {
    let (seen, asked) = routed_run("reviewer", |model| Answer::Say(model.to_owned()));
    assert_eq!(asked, ["m"]);
    assert!(seen.routed.is_empty());
}
