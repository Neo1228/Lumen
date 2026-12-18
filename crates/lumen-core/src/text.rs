//! Small pure text predicates shared across Lumen crates.

/// A slash command starts with `/` and has no further `/` in its first word,
/// so pasted absolute paths (`/usr/bin/env is missing`) stay ordinary prompts.
pub fn is_slash_command(raw: &str) -> bool {
    let first = raw.split_whitespace().next().unwrap_or("");
    first.starts_with('/') && !first[1..].contains('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_commands_exclude_pasted_paths() {
        assert!(is_slash_command("/help"));
        assert!(is_slash_command("  /model gpt"));
        assert!(!is_slash_command("/usr/bin/env is missing"));
        assert!(!is_slash_command("hello /help"));
        assert!(!is_slash_command(""));
    }
}
