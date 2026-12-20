//! Experimental pane: the feature flag registry. Each switch reads and writes a real setting.

use crate::state::FeatureFlag;
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_info_row,
    settings_switch_row,
};

pub(super) fn experimental_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("")];
    for flag in FeatureFlag::ALL {
        let anchor = format!("flag-{}", flag.id());
        if !flag.supported() {
            rows.push(anchored(
                state,
                kp,
                &anchor,
                settings_info_row(
                    flag.title(),
                    format!(
                        "{} {}",
                        tr(flag.description()),
                        tr("Available on macOS only.")
                    ),
                ),
            ));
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
    rows.push(settings_action_row(
        cols,
        "Reset flags",
        "Put every flag back to its default.",
        vec![action_button(state, kp, "flags.reset", "Reset", |s| {
            s.settings_reset_features();
        })],
    ));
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
