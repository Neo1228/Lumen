//! Writing a transcript out of this computer: redaction and Markdown export.

use std::fs;
use std::path::PathBuf;

use crate::State;
use crate::model::RoleKind;
use crate::status::StatusMessage;
use crate::types::PickerKind;

/// Data-directory subfolder for exported transcripts.
const EXPORTS_DIR: &str = "exports";

/// `text` without secrets or home paths, as every export leaves this computer by default.
pub(crate) fn shareable_text(text: &str) -> String {
    lumen_share::redact_text(text, lumen_common::host::home_dir().as_deref()).0
}

impl State {
    /// Write the active transcript as markdown. Without `target` it goes to `<data dir>/exports/`
    /// (never the workspace, which would pollute `git status`); an explicit path is honoured.
    pub(crate) fn export_markdown(&mut self, target: &str) {
        // `/export --raw [path]` keeps secrets and home paths; every other export hides them.
        let target = target.trim();
        match target.strip_prefix("--raw") {
            Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
                self.export_transcript(rest.trim(), false);
            }
            _ => self.export_transcript(target, true),
        }
    }

    /// [`Self::export_markdown`] with redaction chosen by the caller.
    pub(crate) fn export_transcript(&mut self, target: &str, redact: bool) {
        let Some(session) = self.active_session() else {
            return;
        };
        let mut out = format!("# {}\n\n", session.title);
        for msg in &session.messages {
            let who = match msg.role {
                RoleKind::User => "User",
                RoleKind::Assistant => "Assistant",
                RoleKind::System => "System",
            };
            out.push_str(&format!("## {who}\n\n{}\n\n", msg.text));
        }
        let (out, title) = if redact {
            (shareable_text(&out), shareable_text(&session.title))
        } else {
            (out, session.title.clone())
        };
        let slug: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "session" } else { slug };
        let target = if target.trim().is_empty() {
            String::new()
        } else {
            match crate::slash::words::one_path(target, "/export [path]") {
                Ok(path) => path,
                Err(message) => {
                    self.push_system(message);
                    return;
                }
            }
        };
        let target = target.as_str();
        let unnamed = target.is_empty();
        let path = if target.is_empty() {
            self.host
                .data_dir
                .join(EXPORTS_DIR)
                .join(format!("{slug}-transcript.md"))
        } else {
            let given = PathBuf::from(target);
            if given.is_absolute() {
                given
            } else {
                self.ws.cwd.join(given)
            }
        };
        // The write (a long transcript, a slow disk) runs off the UI thread; the result is posted
        // in the session that asked for it.
        let shown = path.display().to_string();
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.exporting_to", &[("shown", &shown)]),
            move || {
                path.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| {
                        // The default name comes from the title, which chats can share.
                        let path = if unnamed {
                            free_export_path(&path, &out)?
                        } else {
                            path.clone()
                        };
                        lumen_core::fsutil::write_atomic(&path, &out)?;
                        Ok(path)
                    })
                    .map_err(|err| err.to_string())
            },
            move |s, written| {
                match written {
                    Ok(path) => s.push_system(format!("Exported {}", path.display())),
                    Err(err) => s.push_system(format!("Export failed: {err}")),
                }
                s.status = StatusMessage::ready();
            },
        );
    }

    /// Export the active transcript as markdown under `<data dir>/exports/` (composer button
    /// and palette).
    pub fn export_current(&mut self) {
        self.palette.picker = PickerKind::None;
        self.export_markdown("");
    }
}

/// `path`, or its next `-2`, `-3`, … sibling that no other export holds. The returned file is
/// reserved; a sibling already holding `text` is used again.
fn free_export_path(path: &std::path::Path, text: &str) -> std::io::Result<PathBuf> {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut candidate = path.to_path_buf();
    let mut number = 1u32;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(err),
            Err(_) if fs::read(&candidate).is_ok_and(|held| held == text.as_bytes()) => {
                return Ok(candidate);
            }
            Err(_) => {
                number = number.saturating_add(1);
                candidate = path.with_file_name(format!("{stem}-{number}.md"));
            }
        }
    }
}
