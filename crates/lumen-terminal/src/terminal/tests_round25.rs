//! Real `/bin/sh` PTY tests for bell, OSC 8 and URL links, and command history extraction.

use super::*;
use crate::testutil::{temp_dir, wait_for};

fn spawn_in(dir: &Path) -> TerminalSession {
    TerminalSession::spawn_with_env(
        dir,
        "/bin/sh",
        &[],
        &[("PS1", "L25> "), ("ENV", "/dev/null")],
        12,
        70,
    )
    .unwrap_or_else(|err| panic!("cannot spawn /bin/sh on a pty: {err}"))
}

fn screen(session: &TerminalSession) -> String {
    session.lines().join("\n")
}

#[test]
fn bell_rings_and_links_arrive_from_a_real_shell() {
    let dir = temp_dir("r25-links");
    let mut session = spawn_in(&dir);
    session.write(
        b"printf '\\033]8;;https://docs.test/page\\033\\\\the docs\\033]8;;\\033\\\\ see https://plain.test/x\\n'\n",
    );
    wait_for("OSC 8 and URL links on screen", || {
        session.poll();
        screen(&session).contains("the docs")
    });
    let targets: Vec<String> = session
        .links()
        .into_iter()
        .map(|link| link.target)
        .collect();
    assert!(
        targets.contains(&"https://docs.test/page".to_owned()),
        "{targets:?}"
    );
    assert!(
        targets.contains(&"https://plain.test/x".to_owned()),
        "{targets:?}"
    );
    // OSC 8 label opens the OSC 8 target, not the label text.
    let line = session
        .lines()
        .into_iter()
        .find(|line| line.contains("the docs"))
        .expect("link row");
    let col = line.find("docs").expect("label column");
    let row = session
        .lines()
        .iter()
        .position(|line| line.contains("the docs"))
        .and_then(|row| u16::try_from(row).ok())
        .expect("row");
    let link = session
        .link_at(row, u16::try_from(col).unwrap_or(0))
        .expect("link under label");
    assert_eq!(link.target, "https://docs.test/page");

    // A live bell is counted once per BEL and consumed by take_bells.
    assert_eq!(session.take_bells(), 0);
    session.write(b"printf '\\007'\n");
    let mut bells = 0_u32;
    wait_for("the bell from the shell", || {
        session.poll();
        bells += session.take_bells();
        bells > 0
    });
    assert_eq!(session.take_bells(), 0, "bells are returned once");
    session.kill();
}

#[test]
fn command_history_survives_non_zero_commands_and_multiline_text() {
    let dir = temp_dir("r25-history");
    let mut session = TerminalSession::spawn_with_env_config(
        &dir,
        "/bin/sh",
        &[
            "-c",
            "stty -echo; \
             printf '\\033]133;A\\007H> \\033]133;B\\007echo first\\n'; \
             printf '\\033]133;C\\007first-out\\n\\033]133;D;0\\007'; \
             printf '\\033]133;A\\007H> \\033]133;B\\007echo lines |\\n'; \
             printf 'more\\n'; \
             printf '\\033]133;C\\007more-out\\n\\033]133;D;3\\007'; \
             printf '\\033]133;A\\007H> \\033]133;B\\007'; \
             echo HIST_''DONE",
        ],
        &[("PS1", "H> "), ("ENV", "/dev/null")],
        10,
        60,
        TerminalConfig::default(),
    )
    .unwrap_or_else(|err| panic!("cannot spawn /bin/sh on a pty: {err}"));
    wait_for("finished command history", || {
        session.poll();
        screen(&session).contains("HIST_DONE") && session.command_history().len() == 2
    });
    let history = session.command_history();
    assert_eq!(history[0], "echo first");
    assert_eq!(history[1], "echo lines |\nmore");
    assert_eq!(session.commands()[1].exit, Some(3));
    session.kill();
}

#[test]
fn bracketed_paste_survives_a_real_shell_paste_mode() {
    let dir = temp_dir("r25-paste");
    let mut session = spawn_in(&dir);
    session.write(b"printf '\\033[?2004h'; stty raw -echo; printf 'P> '; exec cat -v\n");
    wait_for("bracketed paste mode on", || {
        session.poll();
        session.modes().bracketed_paste && screen(&session).contains("P>")
    });
    session.paste("one\ntwo\x1b[201~three");
    wait_for("the sanitised bracketed paste echo", || {
        session.poll();
        let text = screen(&session);
        text.contains("^[[200~one") && text.contains("two") && text.contains("^[[201~")
    });
    let text = screen(&session);
    assert!(
        !text.contains("^[[201~three"),
        "embedded end-of-paste marker was neutralised: {text:?}"
    );
    session.kill();
}

#[test]
fn kitty_keyboard_protocol_mode_is_parsed_from_pty_output() {
    let dir = temp_dir("r25-kitty");
    let mut session = spawn_in(&dir);
    session.write(b"printf '\\033[>1u\\n'\n");
    wait_for("kitty disambiguate mode", || {
        session.poll();
        session.modes().kitty_disambiguate
    });
    assert!(!session.modes().kitty_report_all);
    // Push 3, then pop twice: the stack unwinds past the first push back to the legacy mode.
    session.write(b"printf '\\033[>3u\\033[<u\\033[<u\\n'\n");
    wait_for("kitty mode pop", || {
        session.poll();
        !session.modes().kitty_disambiguate
    });
}
