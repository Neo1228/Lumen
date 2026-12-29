//! The first steps offered in an empty chat until the person has sent a message: three tasks
//! that fit the open folder, each started with one press.

use crate::State;
use crate::i18n::tr;
use crate::model::RoleKind;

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

    /// Send the message of `starter` as the chat's first. A draft the person had typed stays.
    pub fn run_starter(&mut self, starter: Starter) {
        let draft = std::mem::replace(&mut self.composer.draft, tr(starter.ids().1));
        self.composer.caret_to_end();
        self.submit();
        // Not sent (no provider yet): the words stay, ready to send.
        if self.composer.draft.is_empty() {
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
        let data = lumen_core::testutil::TestDir::with_prefix("lumen-starter", "folder");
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
}
