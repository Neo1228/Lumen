//! Who runs this command, and whether it may.

use std::io::{BufRead as _, IsTerminal as _};

use lumen_orchestration::actor::{Action, Actor, Caller, Surface};

use super::*;

/// Refuse what the caller of this command may not do to the run.
pub(crate) fn permit(
    dir: &Path,
    run_id: Option<&str>,
    action: Action<'_>,
) -> Result<Actor, CliError> {
    Orchestrator::open(dir)
        .allow(
            &Caller::this_process(Surface::Cli { confirmed: false }),
            run_id,
            action,
        )
        .map_err(runtime)
}

/// Like [`permit`], for an approval a person may have to give: at a terminal they type a code
/// back. `claims_person`: the command says the answer is a person's. Returns whether the
/// approval is one from a terminal. While the app runs, the person answers there.
pub(crate) fn permit_approval(
    dir: &Path,
    run_id: Option<&str>,
    action: Action<'_>,
    claims_person: bool,
) -> Result<bool, CliError> {
    let coordinator = permit(dir, run_id, action);
    match &coordinator {
        Ok(Actor::Coordinator) if !claims_person => return Ok(false),
        Ok(_) | Err(_) => {}
    }
    let caller = Caller::this_process(Surface::Cli { confirmed: false });
    // An agent stays an agent whatever it types.
    if caller.marked || caller.proof.is_some() || !std::io::stdin().is_terminal() {
        return match coordinator {
            Err(err) => Err(err),
            Ok(_) => Err(runtime("a person answers this: run it at a terminal")),
        };
    }
    if live(dir, "orchestration.list", json!({}))?.is_some() {
        return Err(runtime(
            "the Lumen app is running: answer this in its window",
        ));
    }
    confirm_at_terminal()?;
    let confirmed = Caller {
        surface: Surface::Cli { confirmed: true },
        ..caller
    };
    let actor = Orchestrator::open(dir)
        .allow(&confirmed, run_id, action)
        .map_err(runtime)?;
    if actor == Actor::Terminal {
        Ok(true)
    } else {
        Err(runtime("an agent cannot give a person's answer"))
    }
}

/// A change of what runs, of who may allow it or of a raised limit, with no app to ask in:
/// a person types a code at a terminal, and without one `--confirm` says it. A caller known
/// as an agent is refused either way, as is every caller while `terminal_approvals` is off.
pub(crate) fn permit_settings(
    dir: &Path,
    confirmed: bool,
    changes: &[(&str, String)],
) -> Result<(), CliError> {
    permit(dir, None, Action::Configure { grants: false })?;
    let caller = Caller::this_process(Surface::Cli { confirmed: false });
    if caller.marked || caller.proof.is_some() {
        return Err(runtime("an agent cannot change what runs or raise a limit"));
    }
    if !Store::new(dir).load_config().terminal_approvals {
        return Err(runtime("change this in the Lumen window"));
    }
    let listed: Vec<String> = changes
        .iter()
        .map(|(name, value)| format!("  {name}: {}", lumen_core::visible::reveal(value)))
        .collect();
    if std::io::stdin().is_terminal() {
        eprintln!("this changes:\n{}", listed.join("\n"));
        confirm_at_terminal()
    } else if confirmed {
        Ok(())
    } else {
        Err(runtime(format!(
            "a person decides this; run it at a terminal or pass --confirm:\n{}",
            listed.join("\n")
        )))
    }
}

/// Ask for a code to be typed back. It keeps a command from approving by accident; it does not
/// prove that a person typed it.
pub(crate) fn confirm_at_terminal() -> Result<(), CliError> {
    let code: String = lumen_orchestration::store::secure_token()
        .chars()
        .take(4)
        .collect();
    let mut prompt = std::io::stderr();
    write!(prompt, "Type {code} to confirm: ").map_err(runtime)?;
    prompt.flush().map_err(runtime)?;
    let mut typed = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut typed)
        .map_err(runtime)?;
    if typed.trim() == code {
        Ok(())
    } else {
        Err(runtime("the code does not match; nothing was recorded"))
    }
}

/// Said with an answer given at a terminal, which does not prove who gave it.
pub(crate) fn from_terminal(note: Option<&str>) -> String {
    match note {
        Some(note) => format!("from a terminal, not verified: {note}"),
        None => "from a terminal, not verified".to_owned(),
    }
}
