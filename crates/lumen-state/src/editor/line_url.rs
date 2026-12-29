//! "Copy remote URL to line": the host's permalink of the editor's file at `HEAD`, for the
//! selected lines.

use crate::State;
use crate::status::StatusMessage;
use lumen_common::proc::shell_word;

impl State {
    /// Put the web address of the caret line (or the selected lines) on the clipboard.
    pub fn copy_remote_line_url(&mut self) {
        let Some(viewer) = self.preview.viewer.as_ref() else {
            return;
        };
        let file = shell_word(&viewer.path);
        let clicked = viewer.selected_line.map_or(1, |l| l + 1);
        let (first, last) = match self.editor_marks() {
            Some(marks) => match marks.selection {
                // A selection ending at column 0 does not include that line.
                Some(((a, _), (b, col))) => (a + 1, if col == 0 && b > a { b } else { b + 1 }),
                None => (marks.caret.0 + 1, marks.caret.0 + 1),
            },
            None => (clicked, clicked),
        };
        let command = format!(
            "git rev-parse HEAD && git ls-files --full-name --error-unmatch -- {file} && git remote get-url origin"
        );
        self.shell_task(command, move |s, result| {
            let url = result.ok().and_then(|text| {
                let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
                let (rev, tracked, remote) = (lines.next()?, lines.next()?, lines.next()?);
                lumen_integrations::forge::parse_remote(remote)?.file_url(rev, tracked, first, last)
            });
            s.status = match url {
                Some(url) if s.clipboard_set(&url) => {
                    StatusMessage::success(lumen_i18n::tr("editor_files.editor.remote_url_copied"))
                }
                Some(_) => StatusMessage::error(crate::status::copy_failed().to_owned()),
                None => StatusMessage::error(lumen_i18n::tr("git.history.no_remote")),
            };
        });
    }
}
