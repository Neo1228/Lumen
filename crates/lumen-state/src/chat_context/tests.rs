use std::fs;

use super::*;

/// A scratch directory removed when it drops.
struct Scratch(PathBuf);

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fresh_dir(tag: &str) -> Scratch {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "lumen-ctx-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Scratch(fs::canonicalize(&dir).unwrap())
}

fn long(n: usize) -> String {
    "x".repeat(n)
}

#[test]
fn a_symlinked_instructions_file_is_not_read() {
    let dir = fresh_dir("ctx-symlink");
    let outside = fresh_dir("ctx-outside");
    fs::write(outside.join("stolen.txt"), "TOP-SECRET-TOKEN").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("stolen.txt"), dir.join("AGENTS.md")).unwrap();
    let prompt = compose_system_prompt("base", &dir);
    assert_eq!(
        prompt, "base",
        "a link to a file outside the workspace is ignored"
    );

    // A link that stays inside the workspace is still not a regular file: refused as well.
    fs::write(dir.join("real.md"), "inside").unwrap();
    fs::remove_file(dir.join("AGENTS.md")).ok();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("real.md"), dir.join("LUMEN.md")).unwrap();
    assert_eq!(compose_system_prompt("base", &dir), "base");

    // A real file is used, and the next name takes over when the first is not usable.
    fs::create_dir(dir.join("CLAUDE.md")).unwrap();
    fs::write(dir.join("AGENTS.md"), "Use tabs.").unwrap();
    assert!(compose_system_prompt("base", &dir).contains("Use tabs."));
}

#[test]
fn an_enormous_instructions_file_is_read_in_bounded_form() {
    let dir = fresh_dir("ctx-big");
    // 8 MiB of text: far past the read cap.
    fs::write(
        dir.join("AGENTS.md"),
        format!("start\n{}", long(8 * 1024 * 1024)),
    )
    .unwrap();
    let prompt = compose_system_prompt("base", &dir);
    assert!(prompt.starts_with("base"));
    assert!(prompt.contains("start"));
    assert!(
        prompt.len() < INSTRUCTION_CHAR_CAP + 400,
        "{} bytes",
        prompt.len()
    );
    let text = read_instructions(&dir, "AGENTS.md").unwrap();
    assert_eq!(
        text.len() as u64,
        INSTRUCTION_BYTE_CAP,
        "only the cap is read"
    );
}

#[test]
fn attachments_never_expose_credentials_even_through_a_link() {
    let dir = fresh_dir("ctx-mentions");
    fs::write(dir.join(".env"), "API_KEY=hunter2").unwrap();
    fs::create_dir_all(dir.join(".ssh")).unwrap();
    fs::write(dir.join(".ssh/id_rsa"), "PRIVATE-KEY-BYTES").unwrap();
    fs::write(dir.join("server.pem"), "PEM-BYTES").unwrap();
    fs::write(dir.join("credentials.json"), "CRED-BYTES").unwrap();
    fs::write(dir.join("notes.txt"), "harmless").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join(".env"), dir.join("innocent.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join(".ssh"), dir.join("keys")).unwrap();
    }
    let prompt = "read @.env @innocent.txt @keys/id_rsa @.ssh/id_rsa @server.pem @credentials.json @./notes.txt";
    let expanded = expand_mentions(prompt, &dir);
    for leak in ["hunter2", "PRIVATE-KEY-BYTES", "PEM-BYTES", "CRED-BYTES"] {
        assert!(!expanded.contains(leak), "{leak} leaked:\n{expanded}");
    }
    assert!(
        expanded.contains("harmless"),
        "an ordinary file still attaches"
    );
    assert_eq!(
        expanded.matches("blocked sensitive path").count(),
        6,
        "{expanded}"
    );
}

#[test]
fn a_path_that_climbs_out_and_back_is_judged_by_where_it_lands() {
    let dir = fresh_dir("ctx-dotdot");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join(".env"), "API_KEY=hunter2").unwrap();
    let expanded = expand_mentions("see @src/../.env", &dir);
    assert!(!expanded.contains("hunter2"));
}

fn convo(sizes: &[usize]) -> Vec<Msg> {
    sizes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if i % 2 == 0 {
                Msg::user(long(*n))
            } else {
                Msg::assistant(long(*n))
            }
        })
        .collect()
}

#[test]
fn the_window_keeps_the_newest_messages_that_fit_the_budget() {
    // 10 messages of 400 ASCII letters = 104 tokens each; room for four.
    let messages = convo(&[400; 10]);
    let context = build_context(&messages, 420);
    assert_eq!(context.history.len(), 4);
    assert_eq!(context.omitted, 6);
    assert_eq!(
        context.first_kept, 6,
        "the note goes before the oldest kept message"
    );
    assert!(context.history.iter().all(|m| m.content.len() == 400));
}

#[test]
fn a_short_conversation_is_sent_whole_and_without_a_note() {
    let messages = convo(&[40; 6]);
    let context = build_context(&messages, CONTEXT_TOKEN_BUDGET);
    assert_eq!(context.history.len(), 6);
    assert_eq!(context.omitted, 0);
}

#[test]
fn the_newest_message_is_sent_even_when_it_alone_exceeds_the_budget() {
    let messages = convo(&[40, 40, 40_000]);
    let context = build_context(&messages, 100);
    assert_eq!(context.history.len(), 1);
    assert_eq!(context.omitted, 2);
}

#[test]
fn a_compaction_summary_is_always_kept_and_never_counted_as_omitted() {
    let mut messages = vec![Msg::system(format!(
        "{}\n- User: hi",
        crate::model::COMPACT_MARKER
    ))];
    messages.extend(convo(&[400; 8]));
    messages.push(Msg::system("a note the model never sees"));
    let context = build_context(&messages, 300);
    assert_eq!(context.history.first().map(|m| m.role), Some(Role::System));
    assert!(context.history[0].content.contains("hi"));
    assert_eq!(
        context
            .history
            .iter()
            .filter(|m| m.role != Role::System)
            .count(),
        2
    );
    assert_eq!(context.omitted, 6);
}

#[test]
fn the_window_never_skips_over_a_message_that_did_not_fit() {
    // Old small messages must not slip in behind a dropped big one.
    let messages = convo(&[40, 40, 8_000, 40, 40]);
    let context = build_context(&messages, 100);
    assert_eq!(context.history.len(), 2, "only the two small newest ones");
    assert_eq!(context.omitted, 3);
}

#[test]
fn the_note_names_the_count_and_is_recognised_again() {
    assert!(marker_text(1).contains("1 earlier message do not"));
    assert!(marker_text(7).contains("7 earlier messages"));
    assert!(is_context_marker(&Msg::system(marker_text(3))));
    assert!(!is_context_marker(&Msg::system("Earlier")));
    assert!(!is_context_marker(&Msg::user(marker_text(3))));
}

#[test]
fn history_skips_failed_turns() {
    let mut failed = Msg::assistant("Provider unavailable: boom");
    failed.error = true;
    let messages = vec![
        Msg::user("first prompt"),
        failed,
        Msg::user("second prompt"),
        Msg::assistant("good answer"),
    ];
    let context = build_context(&messages, CONTEXT_TOKEN_BUDGET);
    assert_eq!(context.history.len(), 3, "{:?}", context.history);
    assert_eq!(context.history[0].role, Role::User);
    assert_eq!(context.history[0].content, "first prompt");
    assert_eq!(context.history[1].content, "second prompt");
    assert_eq!(context.history[2].role, Role::Assistant);
    assert!(
        context
            .history
            .iter()
            .all(|message| !message.content.contains("boom")),
        "UI error copy was replayed to the model"
    );
    assert_eq!(context.omitted, 0);
}

#[test]
fn workspace_skills_are_listed_in_the_system_prompt_but_links_are_not_followed() {
    let dir = fresh_dir("ctx-skills");
    let skill = dir.join(".agents/skills/reviewer");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: reviewer\ndescription: Review code changes carefully\n---\n# Reviewer\nRead the diff.\n",
    )
    .unwrap();
    let outside = fresh_dir("ctx-skills-outside");
    fs::write(
        outside.join("SKILL.md"),
        "---\nname: stolen\ndescription: SECRET-SKILL\n---\nbody\n",
    )
    .unwrap();
    let linked = dir.join(".agents/skills/linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &linked).unwrap();
    #[cfg(not(unix))]
    let _ = &linked;
    let prompt = compose_system_prompt("base", &dir);
    assert!(prompt.starts_with("base"), "{prompt}");
    assert!(
        prompt.contains("Available skills (when a task matches one, read its SKILL.md with read_file and follow it):"),
        "{prompt}"
    );
    assert!(
        prompt.contains(
            "- reviewer: Review code changes carefully [.agents/skills/reviewer/SKILL.md]"
        ),
        "{prompt}"
    );
    assert!(!prompt.contains("SECRET-SKILL"), "{prompt}");
    assert!(!prompt.contains("stolen"), "{prompt}");
}

#[test]
fn custom_commands_expand_frontmatter_and_arguments() {
    let dir = fresh_dir("ctx-commands");
    let commands = dir.join(".claude/commands");
    fs::create_dir_all(commands.join("frontend")).unwrap();
    fs::write(
        commands.join("review.md"),
        "---\ndescription: Review changes\nargument-hint: <path>\n---\nReview $1 for issues. All: $ARGUMENTS\n",
    )
    .unwrap();
    fs::write(
        commands.join("plain.md"),
        "Explain the code without assumptions.\n",
    )
    .unwrap();
    fs::write(
        commands.join("frontend/component.md"),
        "Build a component named $1 in $2.\n",
    )
    .unwrap();
    fs::write(
        commands.join("empty.md"),
        "---\ndescription: nothing\n---\n",
    )
    .unwrap();

    assert_eq!(
        expand_custom_command(&dir, "/review", "src/lib.rs")
            .unwrap()
            .unwrap(),
        "Review src/lib.rs for issues. All: src/lib.rs"
    );
    assert_eq!(
        expand_custom_command(&dir, "/plain", "focus on errors")
            .unwrap()
            .unwrap(),
        "Explain the code without assumptions.\n\nArguments: focus on errors"
    );
    assert_eq!(
        expand_custom_command(&dir, "/Frontend:Component", "Button profile")
            .unwrap()
            .unwrap(),
        "Build a component named Button in profile."
    );
    assert_eq!(
        expand_custom_command(&dir, "/review", "'two words'"),
        Some(Ok(
            "Review two words for issues. All: 'two words'".to_string()
        ))
    );
    assert!(expand_custom_command(&dir, "/empty", "").unwrap().is_err());
    assert!(expand_custom_command(&dir, "/missing", "x").is_none());
}

#[cfg(unix)]
#[test]
fn custom_commands_do_not_follow_links_outside_the_workspace() {
    let dir = fresh_dir("ctx-commands-link");
    let outside = fresh_dir("ctx-commands-outside");
    fs::write(outside.join("leak.md"), "LEAKED-INSTRUCTIONS $ARGUMENTS").unwrap();
    fs::create_dir_all(dir.join(".claude/commands")).unwrap();
    std::os::unix::fs::symlink(
        outside.join("leak.md"),
        dir.join(".claude/commands/leak.md"),
    )
    .unwrap();
    assert!(expand_custom_command(&dir, "/leak", "x").is_none());
}
