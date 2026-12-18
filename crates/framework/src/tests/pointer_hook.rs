//! The middle-button pointer hook: registered on the spec and delivered with the hit key.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Cx, El};

use crate::app::AppSpec;

#[derive(Default)]
struct Hooked {
    calls: Vec<(f32, f32, Option<String>)>,
}

fn view(_: &Hooked, _: &mut Cx<Hooked>) -> El {
    lumen_ui::el()
}

fn middle(state: &mut Hooked, x: f32, y: f32, key: Option<String>) {
    state.calls.push((x, y, key));
}

#[test]
fn middle_pointer_hook_is_optional_and_receives_position_and_key() {
    let plain = AppSpec::<Hooked>::new("middle", (40.0, 30.0), Hooked::default, view);
    assert!(plain.on_pointer_middle.is_none());
    let spec = plain.on_pointer_middle(middle);
    let callback = spec.on_pointer_middle.expect("hook registered");
    let mut state = Hooked::default();
    callback(&mut state, 12.0, 8.0, Some("editor.tab.2".into()));
    assert_eq!(
        state.calls,
        vec![(12.0, 8.0, Some("editor.tab.2".to_owned()))]
    );
}
