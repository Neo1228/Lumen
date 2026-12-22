//! Experimental pane: the feature flag registry. Each switch reads and writes a real setting.

use crate::state::FeatureFlag;
use crate::view::prelude::*;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_switch_row,
};

/// Flags the reference Experimental pane lists (platform and opt-in gated).
const PANE_FLAGS: [FeatureFlag; 8] = [
    FeatureFlag::AgentDashboard,
    FeatureFlag::Pet,
    FeatureFlag::Hibernate,
    FeatureFlag::SharedCodexServers,
    FeatureFlag::AppRail,
    FeatureFlag::ActivityCenter,
    FeatureFlag::EphemeralVms,
    FeatureFlag::BunAotRuntime,
];

pub(super) fn experimental_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("a11y_i18n.settings.experimental")];
    for flag in PANE_FLAGS {
        let anchor = format!("flag-{}", flag.id());
        if !flag.supported() {
            continue;
        }
        rows.push(anchored(
            state,
            kp,
            &anchor,
            settings_switch_row(
                state,
                cols,
                flag.title(),
                flag.description(),
                state.feature_enabled(flag),
                &format!("{kp}settings.flag.{}", flag.id()),
                setter(flag),
            ),
        ));
    }
    rows
}

fn set_native_menu(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::NativeMenu, on);
}

fn set_translucency(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Translucency, on);
}

fn set_multi_window(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::MultiWindow, on);
}

fn set_tour(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Tour, on);
}

fn set_pet(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Pet, on);
}

fn set_agent_dashboard(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::AgentDashboard, on);
}

fn set_hibernate(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Hibernate, on);
}

fn set_shared_codex(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::SharedCodexServers, on);
}

fn set_bun_aot(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::BunAotRuntime, on);
}

fn set_app_rail(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::AppRail, on);
}

fn set_activity_center(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::ActivityCenter, on);
}

fn set_new_worktree_card(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::NewWorktreeCardStyle, on);
}

fn set_worktree_card_v2(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::WorktreeCardV2, on);
}

fn set_ephemeral_vms(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::EphemeralVms, on);
}

fn set_orchestration_panel(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::OrchestrationPanel, on);
}

fn set_mobile(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Mobile, on);
}

fn setter(flag: FeatureFlag) -> fn(&mut State, bool) {
    match flag {
        FeatureFlag::NativeMenu => set_native_menu,
        FeatureFlag::Translucency => set_translucency,
        FeatureFlag::MultiWindow => set_multi_window,
        FeatureFlag::Tour => set_tour,
        FeatureFlag::Pet => set_pet,
        FeatureFlag::AgentDashboard => set_agent_dashboard,
        FeatureFlag::Hibernate => set_hibernate,
        FeatureFlag::SharedCodexServers => set_shared_codex,
        FeatureFlag::BunAotRuntime => set_bun_aot,
        FeatureFlag::AppRail => set_app_rail,
        FeatureFlag::ActivityCenter => set_activity_center,
        FeatureFlag::NewWorktreeCardStyle => set_new_worktree_card,
        FeatureFlag::WorktreeCardV2 => set_worktree_card_v2,
        FeatureFlag::EphemeralVms => set_ephemeral_vms,
        FeatureFlag::OrchestrationPanel => set_orchestration_panel,
        FeatureFlag::Mobile => set_mobile,
    }
}
