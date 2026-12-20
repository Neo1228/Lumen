//! Compare flow of the "file changed on disk" banner: the unsaved buffer against the file as it
//! is on disk, opened as a diff tab while the banner keeps offering Reload / Overwrite / Keep.

use std::io::Read;
use std::sync::Arc;

use crate::State;
use crate::git::{CompareText, DiffSource};
use crate::status::StatusMessage;

/// Largest on-disk file the comparison reads.
const MAX_COMPARE_BYTES: u64 = 8 * 1024 * 1024;

impl State {
    /// Open a diff of the editor buffer against the file on disk. The conflict prompt stays so
    /// the choice (reload, overwrite or keep editing) is still pending when the tab is closed.
    pub fn compare_editor_with_disk(&mut self) -> bool {
        let Some(editor) = self.editor.as_ref() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.nothing_to_reload"));
            return false;
        };
        let (path, buffer) = (editor.path.clone(), editor.text.clone());
        let full = self.cwd.join(&path);
        let mut bytes = Vec::new();
        let disk = match std::fs::File::open(&full)
            .and_then(|file| file.take(MAX_COMPARE_BYTES).read_to_end(&mut bytes))
        {
            // A deleted file compares as empty: every buffer line shows as added.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.compare_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return false;
            }
            Ok(_) => match lumen_editor::editor::decode(&bytes) {
                Ok(decoded) => decoded.text,
                Err(_) => {
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.compare_binary_on_disk",
                    ));
                    return false;
                }
            },
        };
        let source = DiffSource::Compare(Arc::new(CompareText { disk, buffer }));
        // The diff is dropped by the panel when it belongs to another workspace's read.
        if self.scm.cwd != self.cwd {
            self.scm.cwd = self.cwd.clone();
        }
        self.open_diff_for(&path, None, source, None);
        true
    }
}
