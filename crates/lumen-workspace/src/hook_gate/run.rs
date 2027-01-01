//! Running the gates around a tool call and before a turn ends.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_common::sandbox::{self, Level};
use serde_json::{Value, json};

use super::decision::{Decision, REPORT_LINES, decision, failure, tail};
use super::matcher::matches;
use super::{
    Gate, GateCall, HookGate, POST_TOOL_EVENT, PRE_TOOL_EVENT, STOP_EVENT, StopFailure, Verdict,
};
use crate::hooks::{self, HookOutcome, Script};

const RESULT_CHARS: usize = 8_000;

/// What a pre-tool gate is told about `call`, which runs in `dir`.
pub(super) fn pre_tool_payload(call: GateCall<'_>, dir: &Path) -> Value {
    json!({
        "event": PRE_TOOL_EVENT,
        "tool": call.tool,
        "arguments": call.arguments,
        "cwd": dir,
        "agent": call.agent,
        "subagent": call.subagent,
    })
}

impl HookGate {
    fn run(
        &self,
        gate: &Gate,
        dir: &Path,
        payload: &Value,
        cancel: &AtomicBool,
    ) -> (HookOutcome, Vec<String>) {
        let mut lines = Vec::new();
        let script = Script {
            cwd: dir,
            command: &gate.command,
            env: &[],
        };
        let payload = payload.to_string();
        let mut sink = |_: hooks::HookStream, line: &str| {
            lines.push(line.to_owned());
            if lines.len() > 2 * REPORT_LINES {
                lines.drain(..REPORT_LINES);
            }
        };
        let level = if gate.sandboxed {
            sandbox::load_level(&self.data_dir)
        } else {
            Level::Off
        };
        let outcome = if level == Level::Off {
            hooks::run_shell_streaming(
                &script,
                gate.event,
                &payload,
                gate.timeout,
                cancel,
                &mut sink,
            )
        } else {
            let outcome = hooks::run_confined_streaming(
                &script,
                level,
                &self.data_dir,
                gate.event,
                &payload,
                gate.timeout,
                cancel,
                &mut sink,
            );
            // Exit 2 is the policy speaking, not the sandbox.
            if !outcome.ok && outcome.exit_code != Some(2) {
                let note = "[the hook ran under the command sandbox; \"sandbox\": false in its \
                            .lumen/hooks.json entry opts it out]";
                if lines.is_empty() {
                    lines.push(outcome.stderr.trim().to_owned());
                }
                lines.push(note.to_owned());
            }
            outcome
        };
        (outcome, lines)
    }

    fn matching<'a>(&'a self, event: &'a str, tool: &'a str) -> impl Iterator<Item = &'a Gate> {
        self.gates
            .iter()
            .filter(move |gate| gate.event == event && matches(&gate.tools, tool))
    }

    /// Ask the pre-tool gates about `call`, which runs in `dir`. Deny wins over ask, ask over
    /// allow.
    #[must_use]
    pub fn before_tool(&self, call: GateCall<'_>, dir: &Path, cancel: &AtomicBool) -> Verdict {
        if let Some(reason) = &self.broken {
            return Verdict::Deny(reason.clone());
        }
        let payload = pre_tool_payload(call, dir);
        let mut ask = None;
        for gate in self.matching(PRE_TOOL_EVENT, call.tool) {
            if let Some(script) = gate
                .pinned
                .as_ref()
                .and_then(|pinned| pinned.changed(&self.workspace, &gate.command))
            {
                return Verdict::Deny(format!(
                    "the script `{script}` of hook `{}` changed after the gates were read; \
                     blocking hooks fail closed. Start a new turn to apply the new script",
                    gate.command
                ));
            }
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                return Verdict::Deny("stopped while a hook was running".to_owned());
            }
            if let Some(problem) = failure(gate, &outcome) {
                let said = tail(&lines, &outcome);
                let message = if outcome.exit_code == Some(2) {
                    format!("denied by hook `{}`: {said}", gate.command)
                } else {
                    format!("{problem}; blocking hooks fail closed. {said}")
                };
                return Verdict::Deny(message.trim_end().to_owned());
            }
            match decision(&outcome.stdout) {
                // The capture is full: a decision may be in the part that was cut off.
                Decision::None if outcome.stdout.len() >= hooks::MAX_OUTPUT_BYTES => {
                    return Verdict::Deny(format!(
                        "hook `{}` printed more than can be read; blocking hooks fail closed",
                        gate.command
                    ));
                }
                Decision::None => {}
                Decision::Said { word, reason } => match word.as_str() {
                    "allow" | "approve" => {}
                    "ask" => {
                        ask.get_or_insert(format!("hook `{}` asks: {reason}", gate.command));
                    }
                    _ => {
                        return Verdict::Deny(format!(
                            "denied by hook `{}`: {reason}",
                            gate.command
                        ));
                    }
                },
                Decision::Unreadable => {
                    return Verdict::Deny(format!(
                        "hook `{}` printed a decision that cannot be read; blocking hooks fail \
                         closed",
                        gate.command
                    ));
                }
            }
        }
        ask.map_or(Verdict::Allow, Verdict::Ask)
    }

    /// Run the post-tool checks of `call`; the returned report goes to the model.
    #[must_use]
    pub fn after_tool(
        &self,
        call: GateCall<'_>,
        result: &str,
        failed: bool,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let excerpt: String = result.chars().take(RESULT_CHARS).collect();
        let payload = json!({
            "event": POST_TOOL_EVENT,
            "tool": call.tool,
            "arguments": call.arguments,
            "result": excerpt,
            "failed": failed,
            "cwd": dir,
            "agent": call.agent,
            "subagent": call.subagent,
        });
        let mut reports = Vec::new();
        for gate in self.matching(POST_TOOL_EVENT, call.tool) {
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            if let Some(problem) = failure(gate, &outcome) {
                reports.push(format!(
                    "[check after {}: {problem}]\n{}",
                    call.tool,
                    tail(&lines, &outcome)
                ));
            } else if let Decision::Said { word, reason } = decision(&outcome.stdout)
                && word != "allow"
                && word != "approve"
            {
                reports.push(format!(
                    "[check after {}: hook `{}`: {reason}]",
                    call.tool, gate.command
                ));
            }
        }
        (!reports.is_empty()).then(|| reports.join("\n"))
    }

    /// Run the stop checks; `Some` while one does not pass.
    #[must_use]
    pub fn stop(
        &self,
        agent: &str,
        subagent: bool,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<StopFailure> {
        let payload = json!({
            "event": STOP_EVENT,
            "cwd": dir,
            "agent": agent,
            "subagent": subagent,
        });
        for gate in self.gates.iter().filter(|gate| gate.event == STOP_EVENT) {
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            let problem = failure(gate, &outcome).or_else(|| match decision(&outcome.stdout) {
                Decision::Said { word, reason } if word != "allow" && word != "approve" => Some(
                    format!("hook `{}` refused completion: {reason}", gate.command),
                ),
                Decision::None | Decision::Said { .. } => None,
                Decision::Unreadable => Some(format!(
                    "hook `{}` printed a decision that cannot be read",
                    gate.command
                )),
            });
            if let Some(problem) = problem {
                return Some(StopFailure {
                    message: format!("{problem}\n{}", tail(&lines, &outcome))
                        .trim_end()
                        .to_owned(),
                    retries: gate.retries,
                });
            }
        }
        None
    }
}
