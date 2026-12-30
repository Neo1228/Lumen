//! Hand a workspace to a bot: the prompt that opens the bot's takeover turn.

/// The text without control characters, cut to `max` characters.
fn clip(text: &str, max: usize) -> String {
    lumen_common::text::printable_chars(text, max)
}

/// The prompt that opens the bot's takeover turn: it asks the owner what to do and waits.
#[must_use]
pub fn kickoff_prompt(workspace: &str, path: &str) -> String {
    let workspace = clip(workspace, 200);
    let workspace = if workspace.is_empty() {
        "the workspace"
    } else {
        &workspace
    };
    format!(
        "[Workspace taken over: {workspace} at {path}.] The owner handed this workspace to you; it is now your working folder.\n\nDo not run commands. Reply with exactly this line and nothing else, then wait: \"I've taken over {workspace}. What should I do with it?\""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takeover_prompt_names_the_folder_and_asks_for_the_goal() {
        let ask = kickoff_prompt("Relay\n", "/work/relay");
        assert!(ask.contains("Relay at /work/relay"));
        assert!(ask.contains("\"I've taken over Relay. What should I do with it?\""));
        assert!(kickoff_prompt(" ", "/w").contains("I've taken over the workspace."));
    }
}
