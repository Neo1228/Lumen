//! What this process gives the surfaces that run without a chat on screen: the redactor of
//! their ledgers, the instructions a bot may ask for, and the provider turns of orchestration
//! workers.

use std::path::Path;
use std::sync::{Arc, Once};

use lumen_orchestration::agent::AgentOutput;
use lumen_orchestration::{ProviderHost, ProviderTask};
use lumen_provider::record::Recording;
use lumen_provider::{
    ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, ChatEvent, ChatMessage,
    ChatRequest, Effort, HarnessMode, ProviderRegistry, Role,
};

use crate::State;

impl State {
    /// Give orchestration, bots and recorded turns of this process what they need. A `State`
    /// does this when it is made; a command that drives runs without one calls it itself.
    pub fn install_host_services() {
        install();
    }
}

pub(super) fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        lumen_provider::record::set_ledger_redactor(crate::session::shareable_text);
        lumen_bots::set_instruction_composer(compose);
        lumen_orchestration::set_provider_host(Arc::new(RegistryHost {
            registry: ProviderRegistry::discover_in,
        }));
    });
}

/// The prompt a chat in `cwd` would send: its approved instructions files and skills index.
fn compose(data_dir: &Path, system: &str, cwd: &Path) -> String {
    crate::chat_context::compose_system_prompt(
        system,
        cwd,
        &lumen_workspace::content_pins::ContentPins::new(data_dir),
    )
}

/// Orchestration agents as turns of the provider registry.
struct RegistryHost {
    registry: fn(&Path) -> ProviderRegistry,
}

/// The approval hook of a worker's turn: yes or no from the run's permission queue. Questions,
/// plans and secrets need a chat, and a request only a person may answer is refused when the
/// coordinator can answer the queue.
fn worker_hook(task: &ProviderTask) -> ApprovalHook {
    let approve = Arc::clone(&task.approve);
    let coordinator_answers = lumen_orchestration::Store::new(&task.data_dir)
        .load_config()
        .coordinator_approvals;
    Arc::new(move |request: ApprovalRequest| {
        let unanswerable =
            request.kind != ApprovalKind::Tool || (request.context.explicit && coordinator_answers);
        if unanswerable {
            return ApprovalDecision::Deny;
        }
        // The run log keeps what was asked: without keys or home folder paths.
        let action =
            crate::session::shareable_text(&format!("{}: {}", request.tool, request.detail));
        let reason =
            crate::session::shareable_text(request.context.reason.as_deref().unwrap_or_default());
        let verdict = approve(&action, &reason);
        lumen_provider::record::answered_by(verdict.by);
        if verdict.allowed {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        }
    })
}

fn failed(error: String) -> AgentOutput {
    AgentOutput {
        code: Some(1),
        stdout: String::new(),
        stderr: error,
        timed_out: false,
    }
}

impl ProviderHost for RegistryHost {
    fn run(&self, task: &ProviderTask) -> AgentOutput {
        let registry = (self.registry)(&task.data_dir);
        let model = if task.model.is_empty() {
            registry
                .models()
                .iter()
                .find(|spec| spec.provider == task.provider && spec.available)
                .map(|spec| spec.id.clone())
        } else {
            Some(task.model.clone())
        };
        let Some(model) = model else {
            return failed(format!("no model of {} is available", task.provider));
        };
        let request = ChatRequest {
            provider: task.provider.clone(),
            model,
            effort: Effort::Medium,
            mode: HarnessMode::Build,
            cwd: task.cwd.clone(),
            extra_roots: Vec::new(),
            system: compose(&task.data_dir, "", &task.cwd),
            messages: vec![ChatMessage {
                role: Role::User,
                content: task.prompt.clone(),
                images: Vec::new(),
                rounds: Vec::new(),
            }],
            cancel: Arc::clone(&task.cancel),
            approval: Some(worker_hook(task)),
            agent_session: None,
            diagnostics: None,
            mcp_servers: Vec::new(),
            budget: Default::default(),
            side: false,
            env: task.env.clone(),
        };
        let recording = Recording {
            data_dir: Some(task.data_dir.clone()),
            session: lumen_orchestration::ledger::session_of(&task.run_id),
            restore_point: true,
        };
        let mut text = String::new();
        let mut done = String::new();
        let mut failure = None;
        let (result, _) = registry.send_recorded(&request, &recording, &mut |event| match event {
            ChatEvent::Delta(delta) => text.push_str(&delta),
            ChatEvent::Done { text } => done = text,
            ChatEvent::Error(error) => failure = Some(error.message),
            _ => {}
        });
        if let Err(err) = result {
            return failed(failure.unwrap_or_else(|| err.to_string()));
        }
        if let Some(error) = failure {
            return failed(error);
        }
        AgentOutput {
            code: Some(0),
            stdout: if done.is_empty() { text } else { done },
            stderr: String::new(),
            timed_out: false,
        }
    }

    fn append_ledger(&self, path: &Path, lines: &str) -> std::io::Result<()> {
        lumen_provider::record::append_ledger(path, lines)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use lumen_common::testutil::TestDir;
    use lumen_orchestration::Verdict;
    use lumen_provider::ModelSpec;

    use super::*;

    fn scripted(data_dir: &Path) -> ProviderRegistry {
        let mut registry = ProviderRegistry::discover_in(data_dir);
        registry.add_fake_model(
            ModelSpec {
                provider: "fake".into(),
                provider_label: "fake".into(),
                id: "worker".into(),
                label: "worker".into(),
                efforts: Effort::ALL.to_vec(),
                available: true,
                note: String::new(),
                agentic: true,
            },
            Arc::new(|request: &ChatRequest, emit: &mut dyn FnMut(ChatEvent)| {
                let ask = request.approval.clone().expect("approval hook");
                let allowed = ask(ApprovalRequest::tool(
                    "run_command",
                    "cargo build --token sk-abcdefghijklmnopqrstuvwxyz012345",
                ));
                emit(ChatEvent::Done {
                    text: format!("{}: {allowed:?}", request.system),
                });
            }),
        );
        registry
    }

    #[test]
    fn a_worker_turn_asks_the_queue_reads_instructions_and_is_recorded() {
        State::install_host_services();
        let dir = TestDir::with_prefix("lumen-services", "worker");
        let data = dir.join("data");
        let cwd = dir.join("repo");
        std::fs::create_dir_all(cwd.join(".git")).unwrap();
        std::fs::write(cwd.join("AGENTS.md"), "Use tabs.\n").unwrap();
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        let task = ProviderTask {
            provider: "fake".into(),
            model: String::new(),
            prompt: "build with sk-abcdefghijklmnopqrstuvwxyz012345".into(),
            cwd,
            data_dir: data.clone(),
            run_id: "r1".into(),
            task_id: "t1".into(),
            cancel: Arc::new(AtomicBool::new(false)),
            approve: Arc::new(move |action, _| {
                seen.lock().unwrap().push(action.to_owned());
                Verdict {
                    allowed: true,
                    by: "user",
                }
            }),
            env: Default::default(),
        };
        let output = RegistryHost { registry: scripted }.run(&task);
        assert_eq!(output.code, Some(0), "{}", output.stderr);
        assert!(output.stdout.contains("Use tabs."), "{}", output.stdout);
        assert!(output.stdout.ends_with("Approve"), "{}", output.stdout);
        let secret = "abcdefghijklmnopqrstuvwxyz";
        let asked = asked.lock().unwrap();
        assert!(
            asked.len() == 1 && asked[0].starts_with("run_command: cargo build"),
            "{asked:?}"
        );
        assert!(!asked[0].contains(secret), "{asked:?}");
        let ledger = lumen_orchestration::ledger::path(&data, "r1");
        let rows = std::fs::read_to_string(&ledger).unwrap();
        assert!(!rows.contains(secret), "no key in any ledger row: {rows}");
        assert!(rows.contains("\"by\":\"user\""), "{rows}");
        let records = super::super::read_records(&ledger);
        assert!(
            records.iter().any(|(record, _)| matches!(
                &record.item,
                crate::evidence::EvidenceItem::Prompt { text, .. } if text.starts_with("build with")
            )),
            "the recorder writes the app's ledger format: {records:?}"
        );
        assert!(records.iter().any(|(record, _)| matches!(
            record.item,
            crate::evidence::EvidenceItem::Approval { allowed: true, .. }
        )));
    }
}
