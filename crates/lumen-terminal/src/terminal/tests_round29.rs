//! Round 29: OSC 7501 program status read from the terminal stream and the probe reply.

use super::*;

fn emu(rows: u16, cols: u16, input: &str) -> Emulator {
    let mut emulator = Emulator::new(rows, cols);
    emulator.feed(input.as_bytes());
    emulator
}

#[test]
fn osc7501_report_is_taken_off_the_emulator() {
    let mut emulator = emu(6, 40, "\x1b]7501;state=working:app=claude-code\x07");
    assert_eq!(
        emulator.take_program_status(),
        vec![ProgramStatusEvent::Report(ProgramStatusReport {
            id: None,
            state: ReportedState::State(ProgramState::Working),
            kind: None,
            progress: None,
            app: Some("claude-code".to_owned()),
            title: None,
            msg: None,
        })]
    );
    assert!(emulator.take_program_status().is_empty());
}

#[test]
fn osc7501_query_is_answered_on_the_pty_channel() {
    let mut emulator = Emulator::new(6, 40);
    emulator.feed(b"\x1b]7501;?\x1b\\");
    let replies = emulator.take_events();
    assert!(replies.iter().any(|event| matches!(
        event,
        Event::PtyWrite(text)
            if text == "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
    )));
    assert!(emulator.take_program_status().is_empty());
}

#[test]
fn osc7501_prompt_start_and_reset_end_records() {
    let mut emulator = emu(
        6,
        40,
        "\x1b]7501;state=done:msg=ZmluaXNoZWQ=\x07\x1b]133;A\x07\x1bc",
    );
    assert_eq!(emulator.take_program_status().len(), 3);
}

#[test]
fn osc7501_invalid_report_is_ignored_and_screen_stays_clean() {
    let emulator = emu(6, 40, "\x1b]7501;state=bogus\x07ok");
    let lines = emulator.live_lines();
    assert!(lines[0].contains("ok"));
}
