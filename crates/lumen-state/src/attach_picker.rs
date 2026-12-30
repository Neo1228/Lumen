//! The composer's + button: a native file chooser run off the UI thread. Images become staged
//! vision attachments, other files @mentions in the draft (the same landing as a file drop).

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use lumen_integrations::browser::PagePromptKind;

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use lumen_i18n::DesktopOs;
use lumen_platform::os_ui::{file_chooser_for, files_chooser_for};

/// An open file chooser: the worker's answer arrives here.
#[derive(Default)]
pub(crate) struct AttachPicker {
    rx: Option<Receiver<Result<Vec<PathBuf>, String>>>,
    /// The page prompt the open dialog answers; `None` for the composer.
    page_prompt: Option<u64>,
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

/// The chooser for this machine, or `None` when there is no native dialog to run.
fn chooser_command(multiple: bool) -> Option<Command> {
    let os = DesktopOs::current();
    let has = |program: &str| lumen_platform::process::find_program(program).is_some();
    if multiple {
        files_chooser_for(os, has)
    } else {
        file_chooser_for(os, has)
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
        self.composer.attach_picker.rx.is_some()
    }

    /// Open the native file chooser; the polled answer stages the picked files.
    pub fn pick_attachments(&mut self) {
        self.set_focus(FocusArea::Chat);
        self.start_file_dialog(true, None);
    }

    /// Whether this machine has a native file dialog; without one a page's upload asks for paths.
    pub(crate) fn has_file_chooser() -> bool {
        chooser_command(true).is_some()
    }

    /// Answer the page's upload prompt with files picked in the native dialog.
    pub fn browser_prompt_choose_files(&mut self) {
        let Some(prompt) = &self.preview.browser_ui.prompt else {
            return;
        };
        let PagePromptKind::FileChooser { multiple } = prompt.kind else {
            return;
        };
        let id = prompt.id;
        self.start_file_dialog(multiple, Some(id));
    }

    fn start_file_dialog(&mut self, multiple: bool, page_prompt: Option<u64>) {
        if self.composer.attach_picker.rx.is_some() {
            return;
        }
        let Some(command) = chooser_command(multiple) else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.attach_picker_unavailable"));
            return;
        };
        // Unbounded: one answer per dialog.
        let (tx, rx) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("lumen-attach-picker".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                let _ = tx.send(run_chooser(command));
            }));
        if spawned.is_err() {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.attach_picker_unavailable"));
            return;
        }
        self.composer.attach_picker.rx = Some(rx);
        self.composer.attach_picker.page_prompt = page_prompt;
    }

    /// Land a finished chooser; true when it changed visible state.
    pub(crate) fn poll_attach_picker(&mut self) -> bool {
        let Some(rx) = self.composer.attach_picker.rx.as_ref() else {
            return false;
        };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(String::new()),
        };
        self.composer.attach_picker.rx = None;
        match outcome {
            Ok(paths) => match self.composer.attach_picker.page_prompt.take() {
                Some(id) => self.upload_picked_paths(id, &paths),
                None => self.attach_picked_paths(&paths),
            },
            Err(_) => {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.attach_picker_unavailable"));
            }
        }
        true
    }

    /// Send the picked files to the prompt that asked for them, if it is still on screen.
    pub(crate) fn upload_picked_paths(&mut self, prompt: u64, paths: &[PathBuf]) {
        let waiting = self.preview.browser_ui.prompt.as_ref().map(|p| p.id) == Some(prompt);
        if !waiting || paths.is_empty() {
            return;
        }
        // NUL-terminated, so a `;` inside a file name is not read as a separator.
        self.preview.browser_ui.prompt_input = paths
            .iter()
            .map(|path| format!("{}\0", path.display()))
            .collect();
        self.browser_prompt_reply(true);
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
    fn picked_files_answer_only_the_prompt_that_asked() {
        use lumen_integrations::browser::{PagePrompt, PagePromptKind};
        let dir = lumen_common::testutil::short_temp_dir();
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.preview.browser_ui.prompt = Some(PagePrompt {
            id: 7,
            kind: PagePromptKind::FileChooser { multiple: true },
            origin: String::new(),
            message: String::new(),
            default_text: String::new(),
        });
        let picked = [dir.join("a;b.txt")];
        state.upload_picked_paths(6, &picked);
        assert!(
            state.preview.browser_ui.prompt.is_some(),
            "a stale dialog answered"
        );
        state.upload_picked_paths(7, &[]);
        assert!(
            state.preview.browser_ui.prompt.is_some(),
            "cancel closed the prompt"
        );
        state.upload_picked_paths(7, &picked);
        assert!(state.preview.browser_ui.prompt.is_none());
    }

    #[test]
    fn chooser_output_lists_absolute_paths_only() {
        // What counts as absolute is the platform's own rule: Windows needs a drive or share.
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        let paths = parse_picked_paths(&format!(
            "{root}a/b.png\n\n  {root}c/d e.rs  \nrelative.txt\n"
        ));
        assert_eq!(
            paths,
            vec![
                PathBuf::from(format!("{root}a/b.png")),
                PathBuf::from(format!("{root}c/d e.rs"))
            ]
        );
        assert!(parse_picked_paths("").is_empty());
    }
}
