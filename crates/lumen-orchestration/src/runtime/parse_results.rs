//! Reading what workers, reviewers and verifiers answered.

use super::mail::quoted;
use super::verdict_schema;
use super::*;

pub(super) fn unknown_task(task_id: &str) -> OrchestrationError {
    OrchestrationError::NotFound(format!("unknown task '{task_id}'"))
}

/// `outcome` as owed work, when it names a gate.
pub(super) fn continuation(run_id: &str, task_id: &str, outcome: Outcome) -> Option<Continuation> {
    matches!(outcome, Outcome::Gate { .. }).then(|| Continuation {
        run_id: run_id.to_owned(),
        task_id: task_id.to_owned(),
        outcome,
    })
}

/// The numbered criteria of one spec, as a prompt names them.
pub(super) fn criteria_lines(spec: &AcceptanceSpec) -> String {
    let mut out = String::new();
    if !spec.goal.trim().is_empty() {
        out.push_str(&format!("Goal of this task: {}\n", spec.goal.trim()));
    }
    for non_goal in spec.non_goals.iter().filter(|text| !text.trim().is_empty()) {
        out.push_str(&format!("Not a goal: {}\n", non_goal.trim()));
    }
    for (number, criterion) in spec.numbered() {
        let how = if criterion.check.is_empty() {
            "approved by a person or an independent verifier".to_owned()
        } else {
            format!("checked by `{}`", command_line(&criterion.check))
        };
        out.push_str(&format!("{number}. {} ({how})\n", criterion.text.trim()));
    }
    out
}

/// What the worker is told it will be judged by, with why the last attempt failed.
pub(super) fn acceptance_brief(task: &Task) -> String {
    let mut out = String::new();
    for gate in &task.gates {
        if let GateSpec::Spec(spec) = gate {
            out.push_str("\nAcceptance criteria, all of which must hold:\n");
            out.push_str(&criteria_lines(spec));
        }
    }
    let failed: Vec<&CriterionResult> = task
        .criteria
        .iter()
        .filter(|result| !result.passed)
        .collect();
    if !failed.is_empty() {
        out.push_str("The last attempt failed:\n");
        for result in failed {
            out.push_str(&format!(
                "- criterion {}: {}\n",
                result.number,
                truncate(result.detail.trim(), 500)
            ));
        }
    }
    out
}

/// The request that asks an independent session to judge the criteria no command checks.
pub(super) fn verifier_prompt(run: &Run, task: &Task, spec: &AcceptanceSpec) -> String {
    let asked: Vec<String> = spec.unbound().iter().map(u32::to_string).collect();
    format!(
        "You are an independent verifier for task '{}' of run {}. You did not do this work. \
         Judge it from the files in this folder, not from what anyone says about it, and change \
         no file.\n\n{}\nTask: {}\nThe worker's own unverified summary: {}\n\nJudge criteria {}; \
         the others are checked by commands. Answer with one JSON object: \
         {{\"criteria\":[{{\"number\":1,\"approved\":true|false,\"note\":\"why\"}}]}}.",
        task.id,
        run.meta.id,
        criteria_lines(spec),
        task.prompt,
        quoted(&task.id, task.summary.as_deref().unwrap_or("(none)")),
        asked.join(", ")
    )
}

/// A judgement for each of `asked` from the verifier's answer; anything it did not approve by
/// number is not approved. `None` when it gave no judgement at all.
pub(super) fn parse_verification(
    output: &AgentOutput,
    asked: &[u32],
) -> Option<Vec<CriterionResult>> {
    let answer = (!output.timed_out && output.ok())
        .then(|| verdict_schema::answer(&output.stdout))
        .flatten();
    let entries = answer
        .as_ref()
        .and_then(|value| value.get("criteria"))
        .and_then(serde_json::Value::as_array)?;
    let results = asked
        .iter()
        .map(|&number| {
            let entry = entries.iter().find(|entry| {
                entry.get("number").and_then(serde_json::Value::as_u64) == Some(u64::from(number))
            });
            let passed = entry
                .and_then(|entry| entry.get("approved"))
                .and_then(serde_json::Value::as_bool)
                == Some(true);
            let detail = entry
                .and_then(|entry| entry.get("note"))
                .and_then(serde_json::Value::as_str)
                .map_or_else(
                    || {
                        if entry.is_some() {
                            String::new()
                        } else {
                            "the verification session did not judge this criterion".to_owned()
                        }
                    },
                    |note| truncate(note, 1_000),
                );
            CriterionResult {
                number,
                passed,
                by: CriterionJudge::Session,
                detail,
                at: now_secs(),
            }
        })
        .collect();
    Some(results)
}

/// Replace the judgements `results` names, keeping the others, in number order.
pub(super) fn merge_judgements(task: &mut Task, results: &[CriterionResult]) {
    task.criteria
        .retain(|known| !results.iter().any(|result| result.number == known.number));
    task.criteria.extend_from_slice(results);
    task.criteria.sort_by_key(|result| result.number);
}

/// One line per criterion, for the task's gate output.
pub(super) fn criteria_report(spec: &AcceptanceSpec, results: &[CriterionResult]) -> String {
    spec.numbered()
        .map(|(number, criterion)| {
            let verdict = results
                .iter()
                .find(|result| result.number == number)
                .map_or(
                    "waiting",
                    |result| {
                        if result.passed { "passed" } else { "failed" }
                    },
                );
            format!("{number}. {verdict}: {}\n", criterion.text.trim())
        })
        .collect()
}

/// Say in a failed spec gate's error which criteria failed.
pub(super) fn name_failed_criteria(run: &mut Run, task_id: &str) {
    let Some(task) = run.task_mut(task_id) else {
        return;
    };
    let failed: Vec<String> = task
        .criteria
        .iter()
        .filter(|result| !result.passed)
        .map(|result| result.number.to_string())
        .collect();
    if !failed.is_empty() && task.error.is_some() {
        task.error = Some(format!("spec gate failed: criteria {}", failed.join(", ")));
    }
}

/// The report the agent wrote itself: a JSON object with a `status` or an `approved`.
pub(super) fn stated_report(output: &AgentOutput) -> Option<(bool, String)> {
    let json = crate::agent::extract_json(&output.stdout)?;
    let value = serde_json::from_str::<serde_json::Value>(json).ok()?;
    let text = |key| value.get(key).and_then(serde_json::Value::as_str);
    if let Some(status) = text("status") {
        let ok = matches!(
            status.trim().to_ascii_lowercase().as_str(),
            "ok" | "done" | "passed" | "success" | "succeeded" | "completed"
        );
        let summary = value
            .get("summary")
            .or_else(|| value.get("message"))
            .or_else(|| value.get("error"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        return Some((ok, summary.to_owned()));
    }
    let approved = value.get("approved").and_then(serde_json::Value::as_bool)?;
    Some((approved, text("summary").unwrap_or("").to_owned()))
}

/// What a worker's run says of its work, from its stdout JSON or its exit status. `Err` when
/// it says nothing about the work: it did not run, was killed, or a provider failed.
pub(super) fn worker_report(
    output: &AgentOutput,
    kind: AgentKind,
) -> Result<(bool, String), String> {
    if output.timed_out {
        return Ok((false, "worker timed out".to_owned()));
    }
    // Never ran: like a process that could not be started, not the work's doing.
    if let Some(why) = lumen_common::proc::launch_failure(output.code, &output.stderr) {
        return Err(format!("cannot start agent {why}"));
    }
    if let Some(report) = stated_report(output) {
        return Ok(report);
    }
    if output.ok() {
        let summary = output
            .stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("done");
        return Ok((true, truncate(summary, 500)));
    }
    let detail = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    let why = format!(
        "agent exited {}: {}",
        output
            .code
            .map_or("without code".to_owned(), |c| c.to_string()),
        clip(detail, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS)
    );
    // A command agent's exit status is its report. A provider's error, and a process that was
    // killed or never ran, is not the work's doing.
    if kind == AgentKind::Command && output.code.is_some() {
        Ok((false, why))
    } else {
        Err(why)
    }
}

/// What a reviewer has to print.
const REVIEW_SHAPE: &str = r#"{"approved": true|false, "summary": "..."}"#;

/// Parse a reviewer's decision: `{"approved": true|false, "summary": "..."}`. `None` when it
/// gave none, with what it said instead.
pub(super) fn parse_reviewer_result(output: &AgentOutput) -> (Option<bool>, String) {
    if output.timed_out {
        return (None, "reviewer timed out".to_owned());
    }
    // Only the schema's boolean decides: a word such as "ok" approves nothing.
    if let Some(value) = verdict_schema::answer(&output.stdout)
        && let Some(approved) = value.get("approved").and_then(serde_json::Value::as_bool)
    {
        let summary = value
            .get("summary")
            .or_else(|| value.get("notes"))
            .or_else(|| value.get("feedback"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        return (
            Some(approved),
            clip(&summary, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS),
        );
    }
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    (
        None,
        truncate(
            &format!(
                "reviewer gave no decision: it must print {REVIEW_SHAPE} with a boolean \
                 `approved` (a `status` word does not approve). It printed: {text}"
            ),
            500,
        ),
    )
}
