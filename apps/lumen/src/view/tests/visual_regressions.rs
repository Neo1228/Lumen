//! One check per class of visual defect: invisible button labels, truncated chips, English left
//! in the Korean interface and scenes that show nothing of their own.

use super::*;
use crate::state::plugin_ui::ButtonVariant as PluginVariant;
use crate::theme_tokens::{contrast_ratio, set_dark};
use crate::view::theme::over;
use lumen_framework::Runtime;

const SIZE: (f32, f32) = (1512.0, 948.0);

fn render(root: &std::path::Path, scene: &str, size: (f32, f32)) -> Runtime<State> {
    let data = root.join("data");
    let _ = std::fs::remove_dir_all(&data);
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    crate::state::i18n::set_current(crate::state::i18n::Language::En);
    let state = State::desktop_in(data, Some(ws), true);
    lumen_framework::render_scene(&crate::app_spec(), state, Some(scene), size, 1.0)
        .unwrap_or_else(|err| panic!("scene {scene}: {err}"))
}

#[test]
fn filled_plugin_buttons_keep_a_readable_label() {
    for dark in [true, false] {
        set_dark(dark);
        for (variant, hovered) in [
            (PluginVariant::Primary, false),
            (PluginVariant::Primary, true),
            (PluginVariant::Danger, false),
            (PluginVariant::Danger, true),
            (PluginVariant::Secondary, false),
            (PluginVariant::Secondary, true),
        ] {
            let (fill, ink, _) = crate::view::plugin_page::button_colors(variant, hovered);
            let surface = over(fill, t().background);
            let ratio = contrast_ratio(ink, surface);
            assert!(
                ratio >= 4.5,
                "{variant:?} hovered={hovered} dark={dark}: {ratio}"
            );
        }
    }
    set_dark(true);
}

#[test]
fn shortcut_sheet_chips_show_their_whole_label() {
    let root = lumen_core::testutil::short_temp_dir();
    let runtime = render(&root, "shortcuts-sheet", SIZE);
    let scene = runtime.scene();
    let chips: Vec<_> = scene
        .hits
        .iter()
        .filter(|hit| {
            hit.key
                .as_deref()
                .is_some_and(|k| k.starts_with("sheet.cat."))
        })
        .collect();
    let cut: Vec<String> = scene
        .texts
        .iter()
        .filter(|text| {
            let (x, y) = (
                text.rect.x + text.rect.w * 0.5,
                text.rect.y + text.rect.h * 0.5,
            );
            chips.iter().any(|chip| {
                let r = chip.rect;
                x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
            })
        })
        .map(|text| text.content.to_string())
        .filter(|text: &String| text.ends_with('…'))
        .collect();
    let chips = chips.len();
    assert!(chips > 5, "only {chips} chips");
    assert!(cut.is_empty(), "truncated: {cut:?}");
}

#[test]
fn korean_chrome_has_no_english_menu_or_page_titles() {
    let root = lumen_core::testutil::short_temp_dir();
    let data = root.join("data");
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    let mut state = State::desktop_in(data, Some(ws), true);
    state.set_language(crate::state::Lang::Ko);
    crate::state::i18n::set_current(crate::state::i18n::Language::Ko);
    for source in [
        "File",
        "Edit",
        "View",
        "Window",
        "Help",
        "New Session",
        "Usage & cost",
        "Session history",
        "Context used",
        "Committed on Branch",
        "Agent finished",
        "New browser profile",
    ] {
        assert_ne!(crate::state::i18n::tr_source(source), source, "{source}");
    }
    crate::state::i18n::set_current(crate::state::i18n::Language::En);
}

#[test]
fn scenes_that_have_their_own_subject_differ_from_home() {
    let root = lumen_core::testutil::short_temp_dir();
    let home = render(&root, "home", SIZE).tree_text().to_owned();
    for scene in [
        "update-pill",
        "notes-split",
        "pane-env",
        "settings-menu-bar",
    ] {
        let tree = render(&root, scene, SIZE).tree_text().to_owned();
        assert_ne!(tree, home, "{scene} shows only the home screen");
    }
}
