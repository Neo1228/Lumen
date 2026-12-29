//! Round 29: OSC 7501 program status read from the terminal stream and the probe reply.

use lumen_core::program_status::{ProgramState, ProgramStatusReport, ReportedState};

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
