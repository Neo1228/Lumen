//! The model picker by keyboard does what its buttons do.

use lumen_common::testutil::TestDir;

use crate::State;
use crate::types::PickerKind;

#[test]
fn picker_enter_on_a_model_with_no_way_in_opens_its_setup() {
    let dir = TestDir::with_prefix("lumen-picker", "no-way-in");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    // The list opens only with a usable connection; do not depend on the machine's CLIs.
    assert!(state.add_fake_model("fake-ready", "ready", |_, _| {}));
    assert!(state.add_unavailable_model("acp-local", "ghost"));
    let before = (state.models.provider.clone(), state.models.model.clone());
    state.set_picker(PickerKind::Models);
    let index = state
        .filtered_models()
        .iter()
        .position(|model| model.provider == "acp-local")
        .expect("listed");
    assert_eq!(state.provider_fix("acp-local"), None);

    state.picker_pick(index);

    assert_eq!(
        (state.models.provider.clone(), state.models.model.clone()),
        before
    );
    assert_eq!(state.palette.picker, PickerKind::None);
    assert!(state.page().is_some(), "AI Accounts is open");
}
