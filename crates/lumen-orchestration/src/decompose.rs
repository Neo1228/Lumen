//! Goal decomposition: ask the coordinator agent for a task graph, or load a plan file.
//!
//! The coordinator is a normal configured agent CLI. Its prompt includes the coordinator prompt,
//! the goal and the JSON plan schema; the first JSON object/array in its output is parsed as a
//! [`Plan`]. A plan file uses the same schema and lets callers skip the coordinator entirely.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::agent::{AgentEnv, extract_json, run_agent_until};
use crate::graph::validate_specs;
use crate::model::{AcceptanceSpec, GateSpec, OrchestrationConfig, Plan, TaskSpec};

/// What [`crate::Orchestrator::plan`] fails with once its caller stops it.
pub const PLANNING_CANCELLED: &str = "planning was cancelled";

/// Build the coordinator prompt for `goal`.
pub fn coordinator_prompt(config: &OrchestrationConfig, goal: &str) -> String {
    format!(
        "{}\n\nGoal:\n{}\n\nReturn only one JSON object with a \"tasks\" array. Each task has \"id\" (letters, digits, -, _), \"title\", \"prompt\", \"deps\" (task ids), and optionally \"gate\" (\"tests\", \"review\" or \"none\"), \"agent\" (program name) and \"max_retries\". Dependencies must be acyclic. Keep tasks small enough for one agent session.",
        config.coordinator_prompt.trim(),
        goal.trim()
    )
}

/// Ask the coordinator agent for a plan. `cwd` is the repository/workspace the goal concerns.
pub fn decompose_with_agent(
    config: &OrchestrationConfig,
    goal: &str,
    cwd: Option<&Path>,
    run_id: &str,
) -> Result<Vec<TaskSpec>, String> {
    decompose_until(config, goal, cwd, run_id, &AtomicBool::new(false))
}

/// [`decompose_with_agent`] that kills the coordinator and what it started once `stop` is set.
pub(crate) fn decompose_until(
    config: &OrchestrationConfig,
    goal: &str,
    cwd: Option<&Path>,
    run_id: &str,
    stop: &AtomicBool,
) -> Result<Vec<TaskSpec>, String> {
    let prompt = coordinator_prompt(config, goal);
    let answer = ask_coordinator(config, &prompt, cwd, run_id, stop)?;
    let planned = |answer: &str| {
        let tasks = parse_plan(answer, config)?;
        check_agent_names(&tasks, config)?;
        Ok::<_, String>(tasks)
    };
    match planned(&answer) {
        Ok(tasks) => Ok(tasks),
        // Once more, told what was wrong with the answer.
        Err(refusal) => {
            let again = format!(
                "{prompt}\n\nYour last answer was refused: {refusal}\nAnswer with the whole \
                 corrected plan."
            );
            planned(&ask_coordinator(config, &again, cwd, run_id, stop)?)
        }
    }
}

/// An agent's plan names agents, never programs: each `agent` is empty, one of the settings'
/// or one Lumen knows.
pub(crate) fn check_agent_names(
    tasks: &[TaskSpec],
    config: &OrchestrationConfig,
) -> Result<(), String> {
    let configured = [
        &config.coordinator_agent.program,
        &config.worker_agent.program,
        &config.reviewer_agent.program,
    ];
    for task in tasks {
        let name = task.agent.trim();
        let known = name.is_empty()
            || configured.iter().any(|program| program.as_str() == name)
            || lumen_agents::spec(name).is_some();
        if !known {
            return Err(format!(
                "task '{}' names the unknown agent '{name}': use a known agent or leave it empty",
                task.id
            ));
        }
    }
    Ok(())
}

/// What the coordinator agent prints for `prompt`.
fn ask_coordinator(
    config: &OrchestrationConfig,
    prompt: &str,
    cwd: Option<&Path>,
    run_id: &str,
    stop: &AtomicBool,
) -> Result<String, String> {
    let timeout = if config.timeout_secs == 0 {
        None
    } else {
        Some(Duration::from_secs(config.timeout_secs.min(600)))
    };
    let env = AgentEnv::default()
        .set("LUMEN_ORCHESTRATION_ROLE", "coordinator")
        .set("LUMEN_ORCHESTRATION_RUN_ID", run_id)
        .set("LUMEN_PROMPT", prompt);
    let stopped = || stop.load(Ordering::SeqCst);
    if stopped() {
        return Err(PLANNING_CANCELLED.to_owned());
    }
    let output = run_agent_until(
        &config.coordinator_agent,
        prompt,
        cwd,
        &env,
        timeout,
        stopped,
    )?;
    if stopped() {
        return Err(PLANNING_CANCELLED.to_owned());
    }
    if output.timed_out {
        return Err("coordinator agent timed out".to_owned());
    }
    if !output.ok() {
        let detail = output.stderr.trim();
        let detail = if detail.is_empty() {
            output.stdout.trim()
        } else {
            detail
        };
        return Err(format!(
            "coordinator agent exited {}: {}",
            output
                .code
                .map_or("without code".to_owned(), |c| c.to_string()),
            crate::model::truncate(detail, 300)
        ));
    }
    Ok(output.stdout)
}

/// Parse a plan from coordinator output or a plan file.
pub fn parse_plan(text: &str, config: &OrchestrationConfig) -> Result<Vec<TaskSpec>, String> {
    let json = extract_json(text).ok_or("coordinator output has no JSON plan")?;
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|err| format!("invalid plan JSON: {err}"))?;
    let mut plan: Plan = if value.is_array() {
        serde_json::from_value(serde_json::Value::Array(
            value.as_array().cloned().unwrap_or_default(),
        ))
        .map(|tasks: Vec<TaskSpec>| Plan { tasks })
        .map_err(|err| format!("invalid task list: {err}"))?
    } else {
        parse_objects(&value)?
    };
    apply_default_gates(&mut plan.tasks, config);
    validate_specs(&plan.tasks)?;
    Ok(plan.tasks)
}

/// Parse `{ "tasks": [ ... ] }` where a task may use `"gate": "tests"|"review"|"none"` or a gates
/// array, `"test_command": "cmd arg"`, and a `"spec"` with `goal`, `non_goals`, `criteria`
/// (`text`, optional `check`) and `verify` (`person` or `session`).
fn parse_objects(value: &serde_json::Value) -> Result<Plan, String> {
    let tasks = value
        .get("tasks")
        .and_then(serde_json::Value::as_array)
        .ok_or("plan JSON needs a \"tasks\" array")?;
    let mut out = Vec::new();
    for item in tasks {
        let id = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or("every task needs a string \"id\"")?
            .to_owned();
        let title = item
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let prompt = item
            .get("prompt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let deps = item
            .get("deps")
            .and_then(serde_json::Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|dep| dep.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let agent = item
            .get("agent")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mut gates = parse_gates(item)?;
        if gates.is_empty()
            && let Some(kind) = item.get("gate").and_then(serde_json::Value::as_str)
        {
            gates = match kind.trim().to_ascii_lowercase().as_str() {
                "tests" | "test" => {
                    let command = item
                        .get("test_command")
                        .and_then(serde_json::Value::as_str)
                        .map(split_command)
                        .filter(|parts| !parts.is_empty());
                    vec![match command {
                        Some(command) => GateSpec::Tests { command },
                        None => GateSpec::default_tests(),
                    }]
                }
                "review" | "reviewer" => vec![GateSpec::default_review()],
                _ => Vec::new(),
            };
        }
        if let Some(value) = item.get("spec") {
            // The plan's own checks come first: a spec is judged on top of them.
            let spec: AcceptanceSpec = serde_json::from_value(value.clone())
                .map_err(|err| format!("invalid spec in task '{id}': {err}"))?;
            gates.push(GateSpec::Spec(spec));
        }
        out.push(TaskSpec {
            id,
            title,
            prompt,
            deps,
            agent,
            gates,
            max_retries: item
                .get("max_retries")
                .and_then(serde_json::Value::as_u64)
                .map(|value| u32::try_from(value).unwrap_or(u32::MAX)),
            timeout_secs: item.get("timeout_secs").and_then(serde_json::Value::as_u64),
        });
    }
    Ok(Plan { tasks: out })
}

fn parse_gates(item: &serde_json::Value) -> Result<Vec<GateSpec>, String> {
    let Some(value) = item.get("gates") else {
        return Ok(Vec::new());
    };
    serde_json::from_value::<Vec<GateSpec>>(value.clone())
        .map_err(|err| format!("invalid gates in task: {err}"))
}

fn split_command(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn apply_default_gates(tasks: &mut [TaskSpec], config: &OrchestrationConfig) {
    for task in tasks {
        if !task.gates.is_empty() {
            continue;
        }
        if config.default_tests_gate {
            task.gates.push(GateSpec::Tests {
                command: config.test_command.clone(),
            });
        }
        if config.default_review_gate {
            task.gates.push(GateSpec::default_review());
        }
    }
}

/// Load a plan file (`--plan <file>`).
pub fn load_plan_file(path: &Path, config: &OrchestrationConfig) -> Result<Vec<TaskSpec>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("cannot read plan {}: {err}", path.display()))?;
    parse_plan(&text, config)
}
