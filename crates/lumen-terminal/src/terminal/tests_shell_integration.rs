//! OSC 133 shell integration on a real `/bin/sh` PTY: prompt marks, command output capture,
//! prompt navigation, exit codes, and the scrollback/palette session options.

use super::*;
use lumen_common::testutil::{temp_dir, wait_for};

fn screen(session: &TerminalSession) -> String {
    session.lines().join("\n")
}

/// A script that prints OSC 133 markers the way an interactive shell does.
const MARKS_SCRIPT: &str = "\
stty -echo;
printf '\\033]133;A\\007L> \\033]133;B\\007echo hi\\n';
printf '\\033]133;C\\007';
i=1; while [ $i -le 20 ]; do echo line$i; i=$((i+1)); done;
printf '\\033]133;D;0\\007';
printf '\\033]133;A\\007L> \\033]133;B\\007sh -c \"echo hello; echo world; exit 2\"\\n';
printf '\\033]133;C\\007';
sh -c 'echo hello; echo world; exit 2';
printf '\\033]133;D;2\\007';
printf '\\033]133;A\\007L> \\033]133;B\\007';
echo DONE_\"\"MARKER\n";

#[test]
fn osc133_marks_drive_prompt_navigation_output_copy_and_exit_status() {
    let dir = temp_dir("osc133");
    let mut session = match TerminalSession::spawn_with_env_config(
        &dir,
        "/bin/sh",
        &["-c", MARKS_SCRIPT],
        &[("PS1", "L> "), ("ENV", "/dev/null")],
        10,
        60,
        TerminalConfig::default(),
    ) {
        Ok(session) => session,
        Err(error) => panic!("cannot spawn /bin/sh on a pty: {error}"),
    };
    wait_for("the marks and final prompt", || {
        session.poll();
        session.commands().len() == 2 && screen(&session).contains("DONE_MARKER")
    });
    // The shell echoes the last command line too; the prompt marks are what matter.
    let prompts = session.prompt_lines();
    assert!(prompts.len() >= 3, "prompt marks: {prompts:?}");
    let commands = session.commands();
    assert_eq!(commands.len(), 2, "two finished commands: {commands:?}");
    assert_eq!(commands[0].exit, Some(0));
    assert!(commands[0].end_line.is_some());
    assert_eq!(commands[1].exit, Some(2));
    assert!(commands[1].failed());
    let output = session.last_command_output().expect("last command output");
    assert!(
        output.contains("hello") && output.contains("world"),
        "{output:?}"
    );
    assert!(!output.contains("line20"));
    // Finished command lines are available to the command history picker.
    assert_eq!(
        session.command_history(),
        vec![
            "echo hi".to_owned(),
            "sh -c \"echo hello; echo world; exit 2\"".to_owned(),
        ]
    );

    // Previous prompt navigation moves the view into the history; next returns.
    let start_offset = session.view_offset();
    assert_eq!(start_offset, 0);
    assert!(session.jump_prompt(true), "previous prompt scrolls back");
    assert!(session.view_offset() > 0, "view left the live screen");
    let first = session.view_offset();
    assert!(session.jump_prompt(true) || session.view_offset() > 0);
    assert!(session.jump_prompt(false), "next prompt moves forward");
    assert!(session.view_offset() < first || session.view_offset() == 0);
}

/// A command's output can print marks of its own; they must not rename it in the history.
#[test]
fn only_the_first_command_start_names_the_command() {
    let dir = temp_dir("osc133-rename");
    let script = "printf '\\033]133;A\\007\\033]133;C;cmdline_url=cat%%20log\\007\
        \\033]133;C;cmdline_url=other\\007\\033]133;D;0\\007'; echo DONE_MARKER";
    let mut session = TerminalSession::spawn_with_args(&dir, "/bin/sh", &["-c", script], 10, 60)
        .unwrap_or_else(|err| panic!("cannot spawn /bin/sh on a pty: {err}"));
    wait_for("the marks", || {
        session.poll();
        screen(&session).contains("DONE_MARKER")
    });
    assert_eq!(session.command_history(), ["cat log"]);
}

fn spawn_program(dir: &Path, program: &str) -> TerminalSession {
    TerminalSession::spawn_with_args(dir, program, &[], 8, 40)
        .unwrap_or_else(|err| panic!("cannot spawn {program}: {err}"))
}

#[test]
fn file_line_paths_on_screen_are_links() {
    let dir = temp_dir("path-links");
    let mut session = spawn_program(&dir, "/bin/sh");
    session.write(b"echo 'error at crates/app.rs:42:7 and /tmp/log.txt:3 done'\n");
    wait_for("the paths on screen", || {
        session.poll();
        screen(&session).contains("crates/app.rs:42:7")
    });
    let targets: Vec<String> = session
        .links()
        .into_iter()
        .map(|link| link.target)
        .collect();
    assert!(
        targets.contains(&"crates/app.rs:42:7".to_owned()),
        "{targets:?}"
    );
    assert!(
        targets.contains(&"/tmp/log.txt:3".to_owned()),
        "{targets:?}"
    );
    session.kill();
}
