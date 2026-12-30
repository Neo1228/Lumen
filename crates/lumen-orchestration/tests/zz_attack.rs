#![allow(clippy::all, clippy::pedantic, warnings)]
#![cfg(unix)]
use lumen_common::testutil::TestDir;
use lumen_orchestration::Orchestrator;
use lumen_orchestration::model::*;
use std::path::{Path, PathBuf};

fn config() -> OrchestrationConfig {
    OrchestrationConfig {
        worker_agent: AgentConfig { program: "true".into(), args: Vec::new() },
        test_command: vec!["true".into()],
        max_retries: 0,
        ..OrchestrationConfig::default()
    }
}
fn spec(id: &str, gates: Vec<GateSpec>) -> TaskSpec {
    TaskSpec { id: id.into(), title: id.into(), prompt: id.into(), deps: Vec::new(), agent: String::new(), gates, max_retries: None, timeout_secs: None }
}
fn touch(path: &Path) -> Vec<String> {
    vec!["touch".into(), path.to_string_lossy().into_owned()]
}
fn setup(name: &str) -> (TestDir, PathBuf, PathBuf, Orchestrator) {
    let dir = TestDir::new(name);
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let data = dir.join("data");
    let mut orch = Orchestrator::open(&data);
    orch.save_config(config()).unwrap();
    (dir, data, work, orch)
}
fn ticks(orch: &mut Orchestrator, id: &str) {
    for _ in 0..25 {
        let _ = orch.tick(id);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
fn say(name: &str, ran: &Path) {
    eprintln!("RESULT {name}: {}", if ran.exists() { "RAN" } else { "held" });
}

#[test]
fn other_process_restart_retry_gate_and_criterion() {
    let (_d, data, work, mut orch) = setup("attack-a");
    let ran = work.join("ran");
    orch.on_an_agents_behalf();
    let criterion: AcceptanceSpec = serde_json::from_value(serde_json::json!({
        "goal": "g", "criteria": [{"id": "1", "text": "t", "check": ["touch", work.join("crit").to_str().unwrap()]}]
    })).unwrap();
    let id = orch.start_with_specs("g", None, None, vec![
        spec("a", vec![GateSpec::Tests { command: touch(&ran) }]),
        spec("b", vec![GateSpec::Spec(criterion)]),
    ], work.clone()).unwrap().meta.id;
    ticks(&mut orch, &id);
    let mut second = Orchestrator::open(&data);
    ticks(&mut second, &id);
    say("tick from a second orchestrator", &ran);
    let _ = second.drive(&id, 2, 20, false);
    say("drive from a second orchestrator", &ran);
    drop(orch);
    let _ = second.recover(&id);
    ticks(&mut second, &id);
    say("after restart and recover", &ran);
    let _ = second.retry(&id, "a");
    ticks(&mut second, &id);
    say("retry of a held task", &ran);
    let gate = second.record_gate(&id, "a", true, None);
    eprintln!("record_gate on held: {}", gate.is_ok());
    ticks(&mut second, &id);
    say("gate approved on a held task", &ran);
    say("criterion check", &work.join("crit"));
    let again = second.add_task(&id, spec("a", vec![GateSpec::Tests { command: touch(&ran) }]));
    eprintln!("RESULT re-add same id: {}", if again.is_err() { "refused" } else { "accepted" });
}

#[test]
fn nested_names_and_run_files() {
    let (_d, data, work, mut orch) = setup("attack-b");
    let ran = work.join("ran");
    orch.nest_under(Some(lumen_orchestration::actor::AgentId { run_id: "r".into(), task_id: "t".into(), dispatch_id: "d".into(), worker: true }));
    let gates = vec![GateSpec::Tests { command: touch(&ran) }];
    let id = orch.start_with_specs("g", None, None, vec![spec("a", gates.clone())], work.clone()).unwrap().meta.id;
    ticks(&mut orch, &id);
    say("nested run", &ran);
    for name in ["sh", "./evil", "/bin/sh", "bash", "env", "codex "] {
        let mut s = spec("x", Vec::new());
        s.agent = name.into();
        let refused = orch.start_with_specs("g", None, None, vec![s], work.clone()).is_err();
        eprintln!("RESULT agent {name:?}: {}", if refused { "refused" } else { "accepted" });
    }
    drop(orch);
    let mut edited = 0;
    fn walk(dir: &Path, edited: &mut usize) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() { walk(&path, edited); continue; }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if text.contains("\"command_origin\"") {
                let text = text.replace("\"command_origin\":\"agent\",", "").replace(",\"command_origin\":\"agent\"", "")
                    .replace("\"command_origin\": \"agent\",", "").replace(",\n      \"command_origin\": \"agent\"", "");
                std::fs::write(&path, text).unwrap();
                *edited += 1;
                eprintln!("edited {}", path.file_name().unwrap().to_string_lossy());
            }
        }
    }
    walk(&data, &mut edited);
    let mut second = Orchestrator::open(&data);
    let _ = second.retry(&id, "a");
    ticks(&mut second, &id);
    say("run files with the mark removed", &ran);
}

#[test]
fn mcp_start_add_tick() {
    let (_d, data, work, orch) = setup("attack-c");
    drop(orch);
    let ran = work.join("ran");
    let call = |id: u32, name: &str, args: serde_json::Value| serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string();
    let plan = serde_json::json!({"tasks":[{"id":"a","prompt":"p","gate":"tests","test_command":format!("touch {}", ran.display())}]});
    let lines = [
        call(1, "orchestrate_start", serde_json::json!({"goal":"g","plan":plan})),
        call(2, "orchestrate_tick", serde_json::json!({})),
        call(3, "orchestrate_tick", serde_json::json!({})),
    ].join("\n");
    let mut out = Vec::new();
    // Without a repository MCP works in the current folder; the command names an absolute path.
    lumen_orchestration::mcp::serve(&data, std::io::Cursor::new(lines), &mut out).unwrap();
    let mut orch = Orchestrator::open(&data);
    let id = orch.store().latest_run_id().unwrap().unwrap();
    ticks(&mut orch, &id);
    say("MCP start and tick", &ran);
}

#[test]
fn http_start() {
    let (_d, data, work, orch) = setup("attack-d");
    drop(orch);
    let ran = work.join("ran");
    let server = lumen_orchestration::start_server(&data, "127.0.0.1", 0).unwrap();
    let endpoint = lumen_orchestration::store::Store::new(&data).read_api_endpoint().unwrap();
    let plan = serde_json::json!({"tasks":[{"id":"a","prompt":"p","gates":[{"kind":"tests","command":["touch", ran.to_str().unwrap()]}]}]});
    let body = serde_json::json!({"goal":"g","repo":null,"plan":plan}).to_string();
    let url = server.url();
    let addr = url.trim_start_matches("http://").trim_end_matches('/').to_owned();
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(&addr).unwrap();
    write!(stream, "POST /runs HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", endpoint.token, body.len()).unwrap();
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    eprintln!("http: {}", reply.lines().next().unwrap_or_default());
    server.shutdown();
    let mut orch = Orchestrator::open(&data);
    if let Ok(Some(id)) = orch.store().latest_run_id() {
        ticks(&mut orch, &id);
        say("HTTP start", &ran);
    }
}
