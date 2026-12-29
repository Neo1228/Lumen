//! Page prompts (JS dialogs, HTTP auth, file chooser) and failed-load pages.

use lumen_integrations::browser::{LiveCommand, PagePromptKind, PromptReply};

use crate::State;
use crate::os::open_in_browser;

/// Character shown in the password field instead of the typed text.
const MASK_CHAR: char = '•';

/// The password after the field showed `shown`: leading masks are kept characters
/// of `real`, any other characters are newly typed text.
fn apply_masked_edit(real: &str, shown: &str) -> String {
    let kept = shown.chars().take_while(|c| *c == MASK_CHAR).count();
    let typed: String = shown.chars().skip(kept).collect();
    let mut out: String = real.chars().take(kept).collect();
    out.push_str(&typed);
    out
}

/// What the password field displays for `real`.
fn masked(real: &str) -> String {
    real.chars().map(|_| MASK_CHAR).collect()
}

impl super::model::BrowserUi {
    /// Text of the password field: one mask per typed character.
    pub fn prompt_pass_shown(&self) -> String {
        masked(&self.prompt_pass)
    }
}

impl State {
    /// Answer the prompt on screen. `accept` false cancels or dismisses it.
    pub fn browser_prompt_reply(&mut self, accept: bool) {
        let ui = &mut self.preview.browser_ui;
        let Some(prompt) = ui.prompt.take() else {
            return;
        };
        ui.prompt_answered = Some(prompt.id);
        let reply = PromptReply {
            id: prompt.id,
            accept,
            text: std::mem::take(&mut ui.prompt_input),
            username: std::mem::take(&mut ui.prompt_user),
            password: std::mem::take(&mut ui.prompt_pass),
        };
        let reply = match prompt.kind {
            PagePromptKind::Prompt | PagePromptKind::FileChooser { .. } => reply,
            _ => PromptReply {
                text: String::new(),
                ..reply
            },
        };
        self.browser_send(LiveCommand::PromptReply(reply));
    }

    /// Keys while a prompt is up: Escape cancels, Enter accepts prompts without a field.
    pub(super) fn browser_prompt_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        let fieldless = self
            .preview
            .browser_ui
            .prompt
            .as_ref()
            .is_some_and(|prompt| {
                matches!(
                    prompt.kind,
                    PagePromptKind::Alert | PagePromptKind::Confirm | PagePromptKind::BeforeUnload
                )
            });
        let choose = self.preview.browser_ui.file_chooser
            && self
                .preview
                .browser_ui
                .prompt
                .as_ref()
                .is_some_and(|prompt| matches!(prompt.kind, PagePromptKind::FileChooser { .. }));
        match key {
            lumen_input::KeyInput::Enter if choose => self.browser_prompt_choose_files(),
            lumen_input::KeyInput::Escape => self.browser_prompt_reply(false),
            lumen_input::KeyInput::Enter if fieldless => self.browser_prompt_reply(true),
            _ => return false,
        }
        true
    }

    pub fn browser_prompt_set_text(&mut self, text: &str) {
        self.preview.browser_ui.prompt_input = text.to_owned();
    }

    pub fn browser_prompt_set_user(&mut self, text: &str) {
        self.preview.browser_ui.prompt_user = text.to_owned();
    }

    /// `shown` is the masked field text.
    pub fn browser_prompt_set_pass(&mut self, shown: &str) {
        self.preview.browser_ui.prompt_pass =
            apply_masked_edit(&self.preview.browser_ui.prompt_pass, shown);
    }

    /// Retry the page that failed to load.
    pub fn browser_load_retry(&mut self) {
        if let Some(failure) = self.preview.browser_ui.load_failure.take() {
            self.browser_navigate_to(&failure.url);
        }
    }

    /// Open the failed address in the system browser.
    pub fn browser_load_open_external(&mut self) {
        if let Some(failure) = &self.preview.browser_ui.load_failure {
            open_in_browser(&failure.url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_edits_keep_real_text() {
        for (real, shown, want) in [
            ("abc", "•••d", "abcd"),
            ("abc", "••", "ab"),
            ("abc", "", ""),
            ("", "xy", "xy"),
            ("abc", "•••", "abc"),
        ] {
            assert_eq!(apply_masked_edit(real, shown), want, "{real}/{shown}");
        }
        assert_eq!(masked("añb"), "•••");
    }
}

#[cfg(test)]
mod state_tests {
    use lumen_integrations::browser::{
        BrowserStatus, LiveSnapshot, LoadFailure, LoadFailureKind, PagePrompt, PagePromptKind,
    };

    use crate::State;
    use crate::browser::apply::apply_live_snapshot;

    fn snapshot(revision: u64, prompt: Option<PagePrompt>) -> LiveSnapshot {
        LiveSnapshot {
            revision,
            status: BrowserStatus::Connected { port: 9222 },
            prompt,
            ..LiveSnapshot::default()
        }
    }

    fn prompt(id: u64, kind: PagePromptKind) -> PagePrompt {
        PagePrompt {
            id,
            kind,
            origin: "https://a.test".into(),
            message: "hi".into(),
            default_text: "seed".into(),
        }
    }

    #[test]
    fn answered_prompt_stays_hidden_until_the_worker_moves_on() {
        let mut state = State::new_with_data_dir(std::env::temp_dir().join("lumen-prompt-state"));
        apply_live_snapshot(
            &mut state,
            snapshot(1, Some(prompt(1, PagePromptKind::Prompt))),
        );
        assert_eq!(state.preview.browser_ui.prompt_input, "seed");
        state.browser_prompt_set_text("typed");
        state.browser_prompt_reply(true);
        assert!(state.preview.browser_ui.prompt.is_none());
        // A snapshot published before the worker handled the reply must not resurrect it.
        apply_live_snapshot(
            &mut state,
            snapshot(2, Some(prompt(1, PagePromptKind::Prompt))),
        );
        assert!(state.preview.browser_ui.prompt.is_none());
        // The next prompt shows, with its own default text.
        apply_live_snapshot(
            &mut state,
            snapshot(3, Some(prompt(2, PagePromptKind::Confirm))),
        );
        assert_eq!(
            state.preview.browser_ui.prompt.as_ref().map(|p| p.id),
            Some(2)
        );
        // A second reply with nothing on screen is a no-op.
        state.browser_prompt_reply(false);
        state.browser_prompt_reply(false);
        assert!(state.preview.browser_ui.prompt.is_none());
    }

    #[test]
    fn password_is_masked_in_view_and_kept_in_state() {
        let mut state = State::new_with_data_dir(std::env::temp_dir().join("lumen-prompt-pass"));
        state.browser_prompt_set_pass("abc");
        assert_eq!(state.preview.browser_ui.prompt_pass_shown(), "•••");
        state.browser_prompt_set_pass("•••d");
        assert_eq!(state.preview.browser_ui.prompt_pass, "abcd");
    }

    #[test]
    fn retry_navigates_to_the_failed_address_and_clears_the_page() {
        let mut state = State::new_with_data_dir(std::env::temp_dir().join("lumen-prompt-retry"));
        super::super::actions::SUPPRESS_BROWSER_OPS.with(|flag| flag.set(true));
        state.preview.browser_ui.load_failure = Some(LoadFailure {
            url: "http://localhost:3000/".into(),
            error: "net::ERR_CONNECTION_REFUSED".into(),
            kind: LoadFailureKind::Refused,
        });
        state.browser_load_retry();
        assert!(state.preview.browser_ui.load_failure.is_none());
        assert_eq!(state.preview.browser_ui.address, "http://localhost:3000/");
    }
}
