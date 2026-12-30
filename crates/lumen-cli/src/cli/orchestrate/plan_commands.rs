//! The person's yes for the commands of a planning agent, at the command line.

use std::io::{BufRead as _, IsTerminal as _};

use super::*;

/// The flag that says yes for a caller without a terminal.
pub(crate) const ALLOW: &str = "--allow-plan-commands";

/// The commands of `run` that wait, one line each, with the task that would run them.
fn listed(run: &lumen_orchestration::Run) -> Vec<String> {
    run.unapproved_commands()
        .iter()
        .map(|(task, line)| format!("  {task}: {}", lumen_core::visible::reveal(line)))
        .collect()
}

/// Say what waits and who can let it run, on the error stream so that `--json` stays whole.
pub(crate) fn say_waiting(run: &lumen_orchestration::Run, how: &str) {
    let lines = listed(run);
    if !lines.is_empty() {
        eprintln!(
            "the planning agent's plan runs these commands:\n{}\n{how}",
            lines.join("\n")
        );
    }
}

/// Let the waiting commands run when a person says so: by the flag, or at a terminal when
/// `ask` is set. Whether nothing waits any more. An agent never says yes.
pub(crate) fn allow_commands(
    orchestrator: &mut Orchestrator,
    run_id: &str,
    actor: &Actor,
    flag: bool,
    ask: bool,
) -> Result<bool, CliError> {
    let run = orchestrator.run(run_id).map_err(runtime)?;
    let waiting = run.unapproved_commands();
    if waiting.is_empty() {
        return Ok(true);
    }
    if matches!(actor, Actor::Agent(_)) {
        say_waiting(&run, "a person has to approve them");
        return Ok(false);
    }
    if !flag {
        if !ask || !std::io::stdin().is_terminal() {
            say_waiting(&run, &format!("to let them run, pass {ALLOW}"));
            return Ok(false);
        }
        say_waiting(&run, "");
        let mut prompt = std::io::stderr();
        write!(prompt, "Run these commands? [y/N] ").map_err(runtime)?;
        prompt.flush().map_err(runtime)?;
        let mut typed = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut typed)
            .map_err(runtime)?;
        if !matches!(typed.trim(), "y" | "Y" | "yes") {
            return Ok(false);
        }
    }
    let tasks: Vec<String> = waiting.into_iter().map(|(task, _)| task).collect();
    orchestrator
        .approve_commands(run_id, &tasks)
        .map_err(runtime)?;
    Ok(true)
}
