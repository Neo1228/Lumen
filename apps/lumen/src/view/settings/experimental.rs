//! Experimental pane: the feature flag registry. Each switch reads and writes a real setting.

use crate::state::FeatureFlag;
use crate::view::prelude::*;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_switch_row,
};

/// Flags the reference Experimental pane lists (platform and opt-in gated).
const PANE_FLAGS: [FeatureFlag; 4] = [
    FeatureFlag::Pet,
    FeatureFlag::Hibernate,
    FeatureFlag::AppRail,
    FeatureFlag::ActivityCenter,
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

fn set_hibernate(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Hibernate, on);
}

fn set_app_rail(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::AppRail, on);
}

fn set_activity_center(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::ActivityCenter, on);
}

fn setter(flag: FeatureFlag) -> fn(&mut State, bool) {
    match flag {
        FeatureFlag::NativeMenu => set_native_menu,
        FeatureFlag::Translucency => set_translucency,
        FeatureFlag::MultiWindow => set_multi_window,
        FeatureFlag::Tour => set_tour,
        FeatureFlag::Pet => set_pet,
        FeatureFlag::Hibernate => set_hibernate,
        FeatureFlag::AppRail => set_app_rail,
        FeatureFlag::ActivityCenter => set_activity_center,
    }
}
