//! SidebarHome: scenes for `lumen --scene <name>`.
//!
//! Only the SidebarHome owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::{OnboardingStep, State};

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("onboarding-folder", |state| {
        state.scene_onboarding_step(OnboardingStep::Folder);
    }),
    ("onboarding-approval", |state| {
        state.scene_onboarding_step(OnboardingStep::Approval);
    }),
    ("onboarding-folder-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::Folder);
    }),
    ("onboarding-approval-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::Approval);
    }),
    ("home-landing", |state| state.scene_home_landing()),
];

impl State {
    fn scene_onboarding_step(&mut self, step: OnboardingStep) {
        self.open_onboarding();
        self.onboarding_go(step);
    }

    /// An empty chat in a folder that is not a project: the landing replaces the chat intro.
    fn scene_home_landing(&mut self) {
        self.new_session();
    }
}
