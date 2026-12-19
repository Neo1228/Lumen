//! Experimental pane: the feature flag registry. Each switch reads and writes a real setting.

use crate::state::FeatureFlag;
use crate::view::prelude::*;
use crate::view::settings::fields::action_button;
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker_desc, settings_info_row,
    settings_switch_row,
};

pub(super) fn experimental_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker_desc(
        "Feature flags",
        "Opt-in features that are still taking shape.",
    )];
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
    rows.push(settings_group_marker_desc(
        "Reset",
        "Restore all experimental flags to their defaults.",
    ));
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

fn setter(flag: FeatureFlag) -> fn(&mut State, bool) {
    match flag {
        FeatureFlag::NativeMenu => set_native_menu,
        FeatureFlag::Translucency => set_translucency,
        FeatureFlag::MultiWindow => set_multi_window,
        FeatureFlag::Tour => set_tour,
    }
}
