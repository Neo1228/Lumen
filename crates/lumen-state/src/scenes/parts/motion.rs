//! Motion: scenes for `lumen --scene <name>`.
//!
//! Only the Motion owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;

pub(super) const SCENES: &[(&str, SceneBuilder)] = &[
    ("motion-onboarding-provider", |state| {
        state.open_onboarding();
        state.onboarding_go(crate::OnboardingStep::Provider);
    }),
    ("motion-onboarding-provider-light", |state| {
        state.set_theme(false);
        state.open_onboarding();
        state.onboarding_go(crate::OnboardingStep::Provider);
    }),
    ("motion-onboarding-provider-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_onboarding();
        state.onboarding_go(crate::OnboardingStep::Provider);
    }),
    ("motion-feature-agents", |state| {
        state.open_feature_wall();
        state.feature_wall_select(crate::FeatureStep::Agents);
    }),
    ("motion-feature-agents-light", |state| {
        state.set_theme(false);
        state.open_feature_wall();
        state.feature_wall_select(crate::FeatureStep::Agents);
    }),
    ("motion-feature-agents-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_feature_wall();
        state.feature_wall_select(crate::FeatureStep::Agents);
    }),
    ("motion-tour-light", |state| {
        state.set_theme(false);
        state.open_tour();
    }),
    ("motion-tour-ko", |state| {
        state.set_language(crate::Lang::Ko);
        state.open_tour();
    }),
];
