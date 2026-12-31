//! Rendering helpers shared by the contrast, geometry and wording rules.

use super::*;
use lumen_framework::Color;
use lumen_framework::Runtime;
use lumen_i18n::Language;

pub(super) fn scene_sized(name: &str, size: (f32, f32)) -> (TempDir, Runtime<State>) {
    let dir = temp_dir(name);
    let state = State::desktop_in(dir.join("data"), Some(dir.to_path_buf()), true);
    // The window size is part of the state, so the scene is rendered as `--snap` renders it.
    let runtime = lumen_framework::render_scene(&crate::app_spec(), state, Some(name), size, 1.0)
        .unwrap_or_else(|err| panic!("scene {name}: {err}"));
    (dir, runtime)
}

pub(super) const WINDOW: (f32, f32) = (1920.0, 1080.0);

/// `top` at its own alpha over the opaque `base`.
pub(super) fn composite(top: Color, base: Color) -> Color {
    let a = f32::from(top.a) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) * a + f32::from(b) * (1.0 - a)).round() as u8;
    Color::rgb(mix(top.r, base.r), mix(top.g, base.g), mix(top.b, base.b))
}

pub(super) fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

pub(super) const SIZE: (f32, f32) = (1512.0, 948.0);

pub(super) fn render_in(state: State, scene: &str) -> Runtime<State> {
    lumen_framework::render_scene(&crate::app_spec(), state, Some(scene), SIZE, 1.0)
        .unwrap_or_else(|err| panic!("scene {scene}: {err}"))
}

pub(super) fn fresh_state(root: &std::path::Path, language: Language) -> State {
    skip_disk_flush();
    let data = root.join("data");
    let _ = std::fs::remove_dir_all(&data);
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    lumen_i18n::set_current(language);
    State::desktop_in(data, Some(ws), true)
}

pub(super) fn tree(scene: &str, language: Language) -> String {
    let root = lumen_common::testutil::short_temp_dir();
    render_in(fresh_state(&root, language), scene)
        .tree_text()
        .to_owned()
}

pub(super) fn render(root: &std::path::Path, scene: &str, size: (f32, f32)) -> Runtime<State> {
    skip_disk_flush();
    let data = root.join("data");
    let _ = std::fs::remove_dir_all(&data);
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    lumen_i18n::set_current(Language::En);
    let state = State::desktop_in(data, Some(ws), true);
    lumen_framework::render_scene(&crate::app_spec(), state, Some(scene), size, 1.0)
        .unwrap_or_else(|err| panic!("scene {scene}: {err}"))
}
