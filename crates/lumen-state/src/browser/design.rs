//! Design Mode: an element picked on the page, the note typed about it, and the message
//! (text plus element screenshot) that goes into the composer draft.

use lumen_integrations::browser::{BrowserProfile, add_annotation};
use lumen_provider::{ImageAttachment, MAX_IMAGE_BYTES, MAX_IMAGES_PER_MESSAGE, base64_encode};

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// Keyboard focus key of the note field on the picked-element card.
pub const DESIGN_NOTE_KEY: &str = "browser.design.note";
/// Most markup and style characters put into the draft; the saved annotation keeps all of it.
const DRAFT_HTML_CHARS: usize = 2000;
const DRAFT_CSS_CHARS: usize = 1500;

/// The element a Design Mode press picked, waiting for the note.
#[derive(Clone, Debug, Default)]
pub struct DesignPick {
    pub url: String,
    pub selector: String,
    pub html: String,
    pub css: String,
    /// PNG of the element alone; `None` when the page could not be captured.
    pub shot: Option<Vec<u8>>,
    pub note: String,
}

pub(super) type Design = Result<(BrowserProfile, DesignPick), String>;

/// Markdown fence longer than any backtick run inside `body`.
fn fenced(language: &str, body: &str, max_chars: usize) -> String {
    let body = lumen_core::textutil::ellipsize(body.trim(), max_chars);
    let longest = body.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{language}\n{body}\n{fence}")
}

/// The draft text for a picked element: what to change, where, and its markup and style.
fn draft_text(pick: &DesignPick) -> String {
    let mut out = crate::i18n::tr_args(
        "shell_ux.design.draft",
        &[
            ("selector", crate::i18n::Arg::Str(&pick.selector)),
            ("url", crate::i18n::Arg::Str(&pick.url)),
        ],
    );
    let note = pick.note.trim();
    if !note.is_empty() {
        out.push('\n');
        out.push_str(note);
    }
    out.push_str("\n\n");
    out.push_str(&fenced("html", &pick.html, DRAFT_HTML_CHARS));
    out.push('\n');
    out.push_str(&fenced("css", &pick.css, DRAFT_CSS_CHARS));
    out.push('\n');
    out
}

impl State {
    /// Show the note card for a freshly captured element.
    pub(crate) fn browser_design_show(&mut self, pick: DesignPick) {
        self.preview.browser_ui.design = Some(pick);
        self.preview.browser_ui.page_focused = false;
        self.preview.browser_ui.notice = None;
        self.request_focus_key(DESIGN_NOTE_KEY);
    }

    /// The toolbar button: arm the element picker, or leave Design Mode.
    pub fn browser_toggle_design(&mut self) {
        if self.preview.browser_ui.design.is_some() {
            self.browser_design_cancel();
        } else if !self.browser_cancel_pick() {
            self.browser_start_pick(super::PickMode::Annotate);
        }
    }

    pub fn browser_design_note(&mut self, note: &str) {
        if let Some(pick) = self.preview.browser_ui.design.as_mut() {
            pick.note = note.to_owned();
        }
    }

    /// Drop the picked element without adding it to the message.
    pub fn browser_design_cancel(&mut self) {
        self.preview.browser_ui.design = None;
        self.composer.fields.kb_focus = None;
    }

    /// Add the picked element and its note to the composer draft.
    pub fn browser_design_submit(&mut self) {
        let Some(pick) = self.preview.browser_ui.design.take() else {
            return;
        };
        self.composer.fields.kb_focus = None;
        self.browser_design_deliver(pick);
    }

    /// Put `pick` into the composer (text and screenshot chip), show the chat and keep the
    /// annotation on disk. Nothing is sent: the user reads the draft and presses send.
    pub(crate) fn browser_design_deliver(&mut self, pick: DesignPick) {
        let text = draft_text(&pick);
        let mut image_missing = true;
        if let Some(shot) = pick.shot.as_deref()
            && shot.len() <= MAX_IMAGE_BYTES
            && self.composer.pending_images.len() < MAX_IMAGES_PER_MESSAGE
        {
            self.composer.pending_images.push(ImageAttachment {
                name: "element.png".to_owned(),
                media_type: "image/png".to_owned(),
                data: base64_encode(shot),
            });
            image_missing = false;
        }
        self.select_center_chat();
        self.set_focus(FocusArea::Chat);
        if !self.composer.draft.is_empty() {
            self.insert_draft("\n");
        }
        self.insert_draft(&text);
        self.status = StatusMessage::info(crate::i18n::tr(if image_missing {
            "shell_ux.design.added_no_shot"
        } else {
            "shell_ux.design.added"
        }));
        self.mark_dirty();

        let (cwd, data_dir) = (self.ws.cwd.clone(), self.host.data_dir.clone());
        self.spawn_task(
            "browser annotation",
            move || {
                add_annotation(
                    &cwd,
                    &data_dir,
                    &pick.url,
                    &pick.selector,
                    &pick.html,
                    &pick.css,
                    &pick.note,
                )
                .map(|_| ())
                .map_err(|err| {
                    crate::i18n::tr_with("korean.msg.design_annotation_failed", &[("err", &err)])
                })
            },
            |s, result| {
                if let Err(status) = result {
                    s.status = StatusMessage::info(status);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    fn state(tag: &str) -> (State, TestDir) {
        let dir = TestDir::with_prefix("lumen-design", tag).canonical();
        (State::new_with_data_dir(dir.join("data")), dir)
    }

    #[test]
    fn a_noted_element_lands_in_the_draft_with_its_screenshot() {
        let (mut state, _dir) = state("draft");
        state.browser_design_show(DesignPick {
            url: "http://localhost:3000/".to_owned(),
            selector: "main > button".to_owned(),
            html: "<button>Save</button>".to_owned(),
            css: "color: red".to_owned(),
            shot: Some(vec![0x89, b'P', b'N', b'G']),
            note: String::new(),
        });
        state.browser_design_note("make it blue");
        state.browser_design_submit();
        assert!(
            state.composer.draft.contains("main > button"),
            "{}",
            state.composer.draft
        );
        assert!(state.composer.draft.contains("make it blue"));
        assert!(state.composer.draft.contains("<button>Save</button>"));
        assert_eq!(state.pending_images().len(), 1);
        assert!(state.preview.browser_ui.design.is_none());
    }

    #[test]
    fn cancel_leaves_the_draft_alone() {
        let (mut state, _dir) = state("cancel");
        state.browser_design_show(DesignPick::default());
        state.browser_design_cancel();
        assert!(state.composer.draft.is_empty());
        assert!(state.pending_images().is_empty());
    }
}
