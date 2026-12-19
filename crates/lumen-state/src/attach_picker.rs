//! The composer's + button: a native file chooser run off the UI thread. Images become staged
//! vision attachments, other files @mentions in the draft (the same landing as a file drop).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// An open file chooser: the worker's answer arrives here.
#[derive(Default)]
pub(crate) struct AttachPicker {
    rx: Option<Receiver<Result<Vec<PathBuf>, String>>>,
}

/// Paths a chooser printed, one per line; blank lines and relative leftovers are dropped.
pub(crate) fn parse_picked_paths(stdout: &str) -> Vec<PathBuf> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

/// The chooser command for this platform, or `None` when there is no native dialog to run.
fn chooser_command() -> Option<Command> {
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("osascript");
        command.args([
            "-e",
            "set picked to choose file with multiple selections allowed",
            "-e",
            "set out to \"\"",
            "-e",
            "repeat with item_ in picked",
            "-e",
            "set out to out & POSIX path of item_ & linefeed",
            "-e",
            "end repeat",
            "-e",
            "return out",
        ]);
        Some(command)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut command = Command::new("zenity");
        command.args(["--file-selection", "--multiple", "--separator=\n"]);
        Some(command)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Run the chooser to completion: the picked paths (empty when the user cancelled).
fn run_chooser(mut command: Command) -> Result<Vec<PathBuf>, String> {
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    // A cancelled dialog exits non-zero with nothing on stdout.
    Ok(parse_picked_paths(&String::from_utf8_lossy(&output.stdout)))
}

impl State {
    /// True while the file chooser is open.
    pub(crate) fn attach_picker_pending(&self) -> bool {
        self.attach_picker.rx.is_some()
    }

    /// Open the native file chooser; the polled answer stages the picked files.
    pub fn pick_attachments(&mut self) {
        self.set_focus(FocusArea::Chat);
        if self.attach_picker.rx.is_some() {
            return;
        }
        let Some(command) = chooser_command() else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.attach_picker_unavailable"));
            return;
        };
        let (tx, rx) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("lumen-attach-picker".to_owned())
            .spawn(move || {
                let _ = tx.send(run_chooser(command));
            });
        if spawned.is_err() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.attach_picker_unavailable"));
            return;
        }
        self.attach_picker.rx = Some(rx);
    }

    /// Land a finished chooser; true when it changed visible state.
    pub(crate) fn poll_attach_picker(&mut self) -> bool {
        let Some(rx) = self.attach_picker.rx.as_ref() else {
            return false;
        };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(String::new()),
        };
        self.attach_picker.rx = None;
        match outcome {
            Ok(paths) => self.attach_picked_paths(&paths),
            Err(_) => {
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.attach_picker_unavailable"));
            }
        }
        true
    }

    /// Stage chosen files: images as attachments, anything else as an @mention.
    pub(crate) fn attach_picked_paths(&mut self, paths: &[PathBuf]) {
        self.set_focus(FocusArea::Chat);
        for path in paths {
            self.attach_dropped_path(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooser_output_lists_absolute_paths_only() {
        let paths = parse_picked_paths("/a/b.png\n\n  /c/d e.rs  \nrelative.txt\n");
        assert_eq!(
            paths,
            vec![PathBuf::from("/a/b.png"), PathBuf::from("/c/d e.rs")]
        );
        assert!(parse_picked_paths("").is_empty());
    }

    #[test]
    fn a_cancelled_chooser_leaves_the_draft_alone() {
        let mut state = State::headless();
        let before = state.composer().draft.to_owned();
        state.attach_picked_paths(&[]);
        assert_eq!(state.composer().draft, before);
        assert!(!state.attach_picker_pending());
    }
}
