//! `lumen ask|run|send`: run one prompt headlessly against a throwaway `State`.

use crate::error::CliError;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_state::{ApprovalMode, State};

use super::{invalid_argument, spec, state_with_data_dir};

/// Wall-clock limit for one headless prompt turn, in seconds.
const ASK_TIMEOUT_SECS: u64 = 300;
/// How long the headless loop sleeps between state ticks.
const ASK_POLL: Duration = Duration::from_millis(25);

/// One headless prompt answer.
pub(super) struct AskAnswer {
    pub text: String,
    pub error: bool,
    pub failure: Option<String>,
    pub json: serde_json::Value,
}

/// What to do when no provider can serve a turn; there is no window to set one up in.
const CONNECT_HINT: &str = "\nTo connect one: sign in to Claude Code (`claude`) or Codex (`codex login`), \
    or set ANTHROPIC_API_KEY, OPENAI_API_KEY or OPENGATEWAY_API_KEY, then run the command again.";

/// The reason a prompt was refused: the error the turn left in the transcript, else the status.
fn not_sent(state: &State, message_start: usize) -> String {
    let reason = state
        .active_session()
        .and_then(|session| {
            session
                .messages
                .iter()
                .skip(message_start)
                .rev()
                .find(|message| message.error)
        })
        .map_or_else(|| state.status().to_owned(), |message| message.text.clone());
    let hint = if state.has_connection() {
        ""
    } else {
        CONNECT_HINT
    };
    format!("prompt was not sent: {reason}{hint}")
}

/// Run one prompt headlessly in a throwaway state, without printing. Used by `ask` and by
/// `worktree create --prompt`.
pub(super) fn ask_once(
    prompt: &str,
    workspace: Option<&Path>,
    data_dir: Option<&Path>,
    approvals: ApprovalMode,
    new_session: bool,
) -> Result<AskAnswer, CliError> {
    lumen_core::scratch::sweep_in_background();
    let mut state = state_with_data_dir(data_dir);
    state.set_external_polling(false);
    state.set_session_only_writer(true);
    state.set_approval_mode(approvals);
    state.set_unattended(approvals == ApprovalMode::Deny);
    if let Some(workspace) = workspace {
        if !workspace.is_dir() {
            return Err(format!("workspace is not a directory: {}", workspace.display()).into());
        }
        state.set_headless_workspace(
            lumen_core::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf()),
        );
    }
    if new_session {
        state.new_session();
    }
    let message_start = state
        .active_session()
        .map(|session| session.messages.len())
        .unwrap_or(0);
    // The prompt is data (often pasted from an issue or a log): `!cmd` and `/cmd` text goes to the
    // model like any other, never to the shell or the app commands.
    if !state.send_prompt_text(prompt) {
        return Err(not_sent(&state, message_start).into());
    }
    let deadline = Instant::now() + Duration::from_secs(ASK_TIMEOUT_SECS);
    loop {
        state.tick();
        if !state.busy() && state.active_agents() == 0 && !state.has_pending_io() {
            break;
        }
        if Instant::now() >= deadline {
            state.stop();
            return Err(format!("prompt timed out after {ASK_TIMEOUT_SECS}s").into());
        }
        std::thread::sleep(ASK_POLL);
    }
    // Completion hooks run in the background; the loop above waited for them.
    state.tick();
    // Read before anything calls `stop()`, which dismisses it.
    let failure = state.turn_failure().map(str::to_owned);
    let (text, error) = state
        .active_session()
        .map(|session| {
            let msg = session
                .messages
                .iter()
                .skip(message_start)
                .rev()
                .find(|msg| {
                    msg.role == lumen_core::session::RoleKind::Assistant
                        && !msg.text.trim().is_empty()
                });
            match msg {
                Some(msg) => (msg.text.clone(), msg.error),
                None => (String::new(), true),
            }
        })
        .unwrap_or_else(|| (String::new(), true));
    let json = state.ask_result_json(&text, error);
    Ok(AskAnswer {
        text,
        error,
        failure,
        json,
    })
}

pub(super) fn run_ask(args: &[String], data_dir: Option<&Path>) -> Result<i32, CliError> {
    let Some((command, _)) = spec::find(&["ask".to_owned()]) else {
        return Err("internal: the ask command is missing from the command table".into());
    };
    let parsed = spec::parse(command, args)?;
    let json = parsed.has("--json");
    let new_session = parsed.has("--new");
    let workspace = parsed.value("--workspace").map(str::to_owned);
    // Nobody is there to answer a prompt: `deny` refuses every tool call that writes or runs something,
    // `auto` allows them all. The choice is explicit; the desktop's saved mode is never inherited.
    let approvals = match parsed.value("--approvals").unwrap_or("deny") {
        "auto" => ApprovalMode::Auto,
        "deny" => ApprovalMode::Deny,
        "ask" => {
            return Err(invalid_argument(
                "--approvals ask cannot work headlessly (nobody can answer); use deny or auto",
            ));
        }
        other => {
            return Err(invalid_argument(format!(
                "--approvals expects auto or deny, got '{other}'"
            )));
        }
    };
    let prompt = parsed.positionals.join(" ");
    if prompt.trim().is_empty() {
        return Err(invalid_argument(format!(
            "usage: lumen {}",
            command.usage()
        )));
    }
    let workspace_path = workspace.map(std::path::PathBuf::from);
    let answer = ask_once(
        &prompt,
        workspace_path.as_deref(),
        data_dir,
        approvals,
        new_session,
    )?;
    if json {
        println!("{}", super::json_result(&answer.json)?);
    } else {
        println!("{}", answer.text);
    }
    if let Some(failure) = &answer.failure {
        eprintln!("lumen: the turn failed: {failure}");
    }
    Ok(
        if answer.error || answer.failure.is_some() || answer.text.is_empty() {
            1
        } else {
            0
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_prompt_names_the_reason_and_the_way_to_connect() {
        let dir = lumen_common::testutil::temp_dir("ask-refused");
        let mut state = state_with_data_dir(Some(&dir));
        state.new_session();
        let message = not_sent(&state, 0);
        assert!(message.starts_with("prompt was not sent: "), "{message}");
        assert_eq!(
            message.contains("ANTHROPIC_API_KEY"),
            !state.has_connection(),
            "{message}"
        );
    }
}
