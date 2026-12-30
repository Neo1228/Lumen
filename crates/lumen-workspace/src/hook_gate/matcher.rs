//! Which tool calls a gate covers.

/// Other agents' names for the same actions, so one `tools` list covers them.
fn aliases(tool: &str) -> &'static [&'static str] {
    match tool {
        // Every shell of Claude Code and the others; a rule may name the tool or `Bash`.
        "Bash" => &["run_command"],
        "Execute" | "run_shell_command" | "PowerShell" | "Monitor" => &["run_command", "Bash"],
        "Read" => &["read_file"],
        "Write" | "Create" => &["write_file"],
        "ApplyPatch" => &["apply_patch"],
        "replace" => &["replace_in_file", "apply_patch"],
        "Edit" | "MultiEdit" | "NotebookEdit" => &["edit", "replace_in_file", "apply_patch"],
        "Glob" => &["glob"],
        "Grep" => &["search_files"],
        "WebFetch" => &["web_fetch"],
        "Task" => &["task"],
        // The kinds the Agent Client Protocol and Codex give a change to a file.
        "edit" | "delete" | "move" => &["write_file", "replace_in_file", "apply_patch"],
        _ => &[],
    }
}

pub(super) fn matches(patterns: &[String], tool: &str) -> bool {
    let hit = |pattern: &str, name: &str| {
        pattern
            .strip_suffix('*')
            .map_or(pattern == name, |prefix| name.starts_with(prefix))
    };
    patterns.is_empty()
        || patterns.iter().any(|pattern| {
            hit(pattern, tool) || aliases(tool).iter().any(|alias| hit(pattern, alias))
        })
}
