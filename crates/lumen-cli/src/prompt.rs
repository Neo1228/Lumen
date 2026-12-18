//! Headless prompts are data, never commands.

/// Why `prompt` would be run as a command by the composer instead of being sent to the model.
///
/// The desktop composer routes `!cmd` to a shell and `/command` to app commands; a prompt that
/// arrives over SSH or from a script (often pasted from an issue or a log) must never get there.
/// Pasted absolute paths (`/usr/bin/env is missing`) are ordinary prompts.
pub(crate) fn command_like(prompt: &str) -> Option<&'static str> {
    let trimmed = prompt.trim_start();
    if trimmed.starts_with('!') {
        Some("a prompt starting with '!' would run a shell command; rephrase it as a sentence")
    } else if lumen_core::text::is_slash_command(trimmed) {
        Some(
            "a prompt starting with a /command would run an app command; rephrase it as a sentence",
        )
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::command_like;

    #[test]
    fn commands_are_recognised_and_pasted_paths_are_not() {
        assert!(command_like("!ls").is_some());
        assert!(command_like("  !ls").is_some());
        assert!(command_like("/run ls").is_some());
        assert!(command_like("/help").is_some());
        assert!(command_like("/usr/bin/env is missing").is_none());
        assert!(command_like("explain !important").is_none());
        assert!(command_like("hello /help").is_none());
    }
}
