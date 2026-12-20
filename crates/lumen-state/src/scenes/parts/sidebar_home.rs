//! SidebarHome: scenes for `lumen --scene <name>`.
//!
//! Only the SidebarHome owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::{AgentSurface, OnboardingStep, State};

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("onboarding-language", |state| {
        state.scene_onboarding_step(OnboardingStep::Language);
    }),
    ("onboarding-theme", |state| {
        state.scene_onboarding_step(OnboardingStep::Theme);
    }),
    ("onboarding-notifications", |state| {
        state.scene_onboarding_step(OnboardingStep::Notifications);
    }),
    ("onboarding-integrations", |state| {
        state.scene_onboarding_step(OnboardingStep::Integrations);
    }),
    ("onboarding-surface", |state| {
        state.set_agent_default_surface(AgentSurface::Chat);
        state.scene_onboarding_step(OnboardingStep::AgentSurface);
    }),
    ("onboarding-theme-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::Theme);
    }),
    ("onboarding-surface-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.scene_onboarding_step(OnboardingStep::AgentSurface);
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
