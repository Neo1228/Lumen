//! Real `/bin/sh` PTY tests for bell, OSC 8 and URL links, and command history extraction.

use super::*;
use lumen_common::testutil::{temp_dir, wait_for};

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
