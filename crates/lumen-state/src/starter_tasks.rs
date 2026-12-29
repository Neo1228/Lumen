//! The first steps offered in an empty chat until the person has sent a message: three tasks
//! that fit the open folder, each started with one press.

use crate::State;
use crate::model::RoleKind;
use lumen_i18n::tr;

/// A ready-made first task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starter {
    Explain,
    Fix,
    Feature,
    Scaffold,
    Page,
    Plan,
}

impl Starter {
    /// For a folder with something in it.
    const PROJECT: [Self; 3] = [Self::Explain, Self::Fix, Self::Feature];
    /// For an empty folder.
    const EMPTY: [Self; 3] = [Self::Scaffold, Self::Page, Self::Plan];

    /// Catalog ids of the button's words and of the message it sends.
    const fn ids(self) -> (&'static str, &'static str) {
        match self {
            Self::Explain => (
                "ui_polish.starter.explain",
                "ui_polish.starter.explain_prompt",
            ),
            Self::Fix => ("ui_polish.starter.fix", "ui_polish.starter.fix_prompt"),
            Self::Feature => (
                "ui_polish.starter.feature",
                "ui_polish.starter.feature_prompt",
            ),
            Self::Scaffold => (
                "ui_polish.starter.scaffold",
                "ui_polish.starter.scaffold_prompt",
            ),
            Self::Page => ("ui_polish.starter.page", "ui_polish.starter.page_prompt"),
            Self::Plan => ("ui_polish.starter.plan", "ui_polish.starter.plan_prompt"),
        }
    }

    #[must_use]
    pub fn label(self) -> String {
        tr(self.ids().0)
    }

    /// Stable key of its button.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Explain => "chat.starter.explain",
            Self::Fix => "chat.starter.fix",
            Self::Feature => "chat.starter.feature",
            Self::Scaffold => "chat.starter.scaffold",
            Self::Page => "chat.starter.page",
            Self::Plan => "chat.starter.plan",
        }
    }
}

impl State {
    /// What to offer in an empty chat; nothing once any chat has a message of the person's.
    #[must_use]
    pub fn starter_tasks(&self) -> &'static [Starter] {
        let used = self
            .chats
            .sessions
            .iter()
            .any(|session| session.messages.iter().any(|m| m.role == RoleKind::User));
        if used {
            return &[];
        }
        // Only a listing that was read and holds nothing but dot files is an empty folder.
        let empty = self
            .files
            .tree
            .dir_children
            .get("")
            .is_some_and(|entries| entries.iter().all(|(name, _)| name.starts_with('.')));
        if empty {
            &Starter::EMPTY
        } else {
            &Starter::PROJECT
        }
    }

    /// Send the message of `starter` as the chat's first. What the person had typed or
    /// attached stays in the composer; a refused send leaves the starter's words there only
    /// when the composer was empty.
    pub fn run_starter(&mut self, starter: Starter) {
        let draft = std::mem::replace(&mut self.composer.draft, tr(starter.ids().1));
        let images = std::mem::take(&mut self.composer.pending_images);
        self.composer.caret_to_end();
        self.submit();
        self.composer.pending_images = images;
        // `submit` empties the composer only when it sent.
        if self.composer.draft.is_empty() || !draft.is_empty() {
            self.composer.draft = draft;
            self.composer.caret_to_end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Msg;

    #[test]
    fn onboarding_starters_fit_the_folder_and_leave_after_the_first_message() {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-starter", "folder");
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        state.files.tree.dir_children.clear();
        assert_eq!(state.starter_tasks(), Starter::PROJECT);
        state
            .files
            .tree
            .dir_children
            .insert(String::new(), vec![(".git".into(), true)]);
        assert_eq!(state.starter_tasks(), Starter::EMPTY);
        state
            .files
            .tree
            .dir_children
            .insert(String::new(), vec![("src".into(), true)]);
        assert_eq!(state.starter_tasks(), Starter::PROJECT);
        if let Some(session) = state.active_session_mut() {
            session.messages.push(Msg::user("hi"));
        }
        assert!(state.starter_tasks().is_empty());
    }

    #[test]
    fn a_refused_starter_keeps_the_draft_and_the_images() {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-starter", "refused");
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.new_session();
        assert!(state.add_unavailable_model("off", "m"));
        state.models.provider = "off".into();
        state.models.model = "m".into();
        let image = lumen_provider::ImageAttachment {
            name: "a.png".into(),
            media_type: "image/png".into(),
            data: String::new(),
        };
        state.composer.pending_images.push(image);
        state.composer.draft = "my own words".into();
        state.run_starter(Starter::Explain);
        assert_eq!(state.composer.draft, "my own words");
        assert_eq!(state.composer.pending_images.len(), 1);
        assert!(!state.starter_tasks().is_empty(), "nothing was sent");

        state.composer.draft.clear();
        state.run_starter(Starter::Explain);
        assert_eq!(state.composer.draft, tr(Starter::Explain.ids().1));
        assert_eq!(state.composer.pending_images.len(), 1);
    }
}
