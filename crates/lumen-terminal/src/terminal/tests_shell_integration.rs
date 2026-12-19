//! OSC 133 shell integration on a real `/bin/sh` PTY: prompt marks, command output capture,
//! prompt navigation, exit codes, and the scrollback/palette session options.

use super::*;
use crate::testutil::{temp_dir, wait_for};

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

#[test]
fn scrollback_option_and_palette_apply_to_a_session() {
    let dir = temp_dir("scrollback");
    let config = TerminalConfig {
        scrollback: Some(120),
        palette: TerminalPalette::Tundra,
    };
    let mut session = match TerminalSession::spawn_with_env_config(
        &dir,
        "/bin/sh",
        &[
            "-c",
            "i=1; while [ $i -le 300 ]; do echo row$i; i=$((i+1)); done",
        ],
        &[],
        8,
        40,
        config,
    ) {
        Ok(session) => session,
        Err(error) => panic!("cannot spawn /bin/sh on a pty: {error}"),
    };
    wait_for("the output to finish and the shell to exit", || {
        session.poll();
        session.exited
    });
    let history = session.history_len();
    assert!(
        (100..=130).contains(&history),
        "history bounded by the 120-row preference: {history}"
    );
    // The palette is exposed through its default colours and ANSI slots.
    assert_eq!(
        TerminalPalette::Tundra.default_colors().background,
        (0x18, 0x28, 0x23)
    );
    // ANSI red follows the selected palette instead of the default palette.
    let ansi = TerminalPalette::Tundra.ansi();
    assert_eq!(ansi[1], (0xd8, 0x6a, 0x6a));
    assert_ne!(ansi[1], TerminalPalette::Midnight.ansi()[1]);

    // Switching the palette at runtime changes resolved ANSI cell colours.
    let mut session2 = spawn_program(&dir, "/bin/sh");
    session2.set_palette(TerminalPalette::Orchid);
    session2.write(
        b"printf '\\033[31mR'
",
    );
    let wanted = TerminalPalette::Orchid.ansi()[1];
    wait_for("red text with the new palette", || {
        session2.poll();
        let snapshot = session2.snapshot(&Overlay::default());
        snapshot
            .cells
            .iter()
            .flat_map(|row| row.iter())
            .any(|cell| cell.ch == 'R' && cell.fg == Some(wanted))
    });
    let snapshot = session2.snapshot(&Overlay::default());
    let red = snapshot
        .cells
        .iter()
        .flat_map(|row| row.iter())
        .find(|cell| cell.ch == 'R' && cell.fg.is_some())
        .and_then(|cell| cell.fg);
    assert_eq!(red, Some(wanted));
    session2.kill();
}

fn spawn_program(dir: &Path, program: &str) -> TerminalSession {
    TerminalSession::spawn_with_args(dir, program, &[], 8, 40)
        .unwrap_or_else(|err| panic!("cannot spawn {program}: {err}"))
}

#[test]
fn six_named_palettes_are_distinct_and_round_trip_through_ids() {
    assert_eq!(TerminalPalette::ALL.len(), 6);
    let mut seen = std::collections::HashSet::new();
    for palette in TerminalPalette::ALL {
        assert!(seen.insert(palette.id()), "unique id {}", palette.id());
        assert_eq!(TerminalPalette::from_id(palette.id()), Some(palette));
        assert_eq!(palette.ansi().len(), 16);
        let colors = palette.default_colors();
        assert_ne!(colors.foreground, colors.background);
    }
    let backgrounds: std::collections::HashSet<_> = TerminalPalette::ALL
        .iter()
        .map(|palette| palette.default_colors().background)
        .collect();
    assert_eq!(backgrounds.len(), 6, "each palette has its own background");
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
