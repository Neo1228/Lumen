//! Feature switches: the opt-in ones of the Experimental group and the on-by-default ones that
//! Appearance lists.

use crate::state::FeatureFlag;
use crate::view::prelude::*;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_group_marker, settings_switch_row,
};

/// Flags that are on for a new profile: ordinary settings, listed under Appearance.
const APPEARANCE_FLAGS: [FeatureFlag; 3] = [
    FeatureFlag::AppRail,
    FeatureFlag::ActivityCenter,
    FeatureFlag::MultiWindow,
];

pub(in crate::view) fn experimental_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = vec![settings_group_marker("a11y_i18n.settings.experimental")];
    rows.push(flag_row(state, cols, kp, FeatureFlag::Pet));
    rows
}

pub(super) fn appearance_flag_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    APPEARANCE_FLAGS
        .into_iter()
        .map(|flag| flag_row(state, cols, kp, flag))
        .collect()
}

fn flag_row(state: &State, cols: SettingsCols, kp: &str, flag: FeatureFlag) -> El {
    anchored(
        state,
        kp,
        &format!("flag-{}", flag.id()),
        settings_switch_row(
            state,
            cols,
            flag.title(),
            flag.description(),
            state.feature_enabled(flag),
            &format!("{kp}settings.flag.{}", flag.id()),
            setter(flag),
        ),
    )
}

fn set_multi_window(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::MultiWindow, on);
}

fn set_pet(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::Pet, on);
}

fn set_app_rail(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::AppRail, on);
}

fn set_activity_center(state: &mut State, on: bool) {
    state.set_feature(FeatureFlag::ActivityCenter, on);
}

fn setter(flag: FeatureFlag) -> fn(&mut State, bool) {
    match flag {
        FeatureFlag::MultiWindow => set_multi_window,
        FeatureFlag::Pet => set_pet,
        FeatureFlag::AppRail => set_app_rail,
        FeatureFlag::ActivityCenter => set_activity_center,
    }
}
