//! Regressions for the second visual audit: scrim contrast, one permission vocabulary, the
//! upload dialog, localised tool names, vector zoom, dialog actions and failing scenes.

use super::*;
use crate::state::i18n::Language;
use crate::theme_tokens::{contrast_ratio, set_dark};
use crate::view::image_lightbox::{ON_SCRIM, ON_SCRIM_MUTED, SCRIM_A};
use crate::view::theme::over;
use lumen_framework::{Color, Runtime};

const SIZE: (f32, f32) = (1512.0, 948.0);

fn render_in(state: State, scene: &str) -> Runtime<State> {
    lumen_framework::render_scene(&crate::app_spec(), state, Some(scene), SIZE, 1.0)
        .unwrap_or_else(|err| panic!("scene {scene}: {err}"))
}

fn fresh_state(root: &std::path::Path, language: Language) -> State {
    let data = root.join("data");
    let _ = std::fs::remove_dir_all(&data);
    let ws = root.join("ws");
    std::fs::create_dir_all(&ws).expect("create workspace");
    crate::state::i18n::set_current(language);
    State::desktop_in(data, Some(ws), true)
}

fn tree(scene: &str, language: Language) -> String {
    let root = lumen_core::testutil::short_temp_dir();
    render_in(fresh_state(&root, language), scene)
        .tree_text()
        .to_owned()
}

#[test]
fn lightbox_controls_read_on_the_scrim_in_both_themes() {
    for dark in [true, false] {
        set_dark(dark);
        // The brightest thing the scrim can sit on.
        let surface = over(Color::rgba(0, 0, 0, SCRIM_A), Color::rgb(255, 255, 255));
        for ink in [ON_SCRIM, ON_SCRIM_MUTED] {
            let ratio = contrast_ratio(ink, surface);
            assert!(ratio >= 4.5, "dark={dark}: {ratio}");
        }
    }
    set_dark(true);
}

#[test]
fn every_permission_surface_uses_the_same_words() {
    let onboarding = tree("onboarding-approval", Language::En);
    let settings = tree("settings-agent", Language::En);
    for word in ["Ask first", "Run without asking", "Block"] {
        assert!(onboarding.contains(word), "onboarding lacks {word}");
        assert!(settings.contains(word), "settings lack {word}");
    }
    for old in [
        "Ask before tools run",
        "Run tools automatically",
        "Ask before acting",
    ] {
        assert!(
            !onboarding.contains(old) && !settings.contains(old),
            "{old}"
        );
    }
    assert!(onboarding.contains("Asks before edits and commands"));
    assert!(settings.contains("Terminal agent permissions"));
}

#[test]
fn an_upload_offers_the_file_dialog_and_types_paths_only_without_one() {
    let root = lumen_core::testutil::short_temp_dir();
    for chooser in [true, false] {
        let mut runtime = render_in(fresh_state(&root, Language::En), "browser-prompt-file");
        runtime.state_mut().scene_set_file_chooser(chooser);
        runtime.frame(0.0);
        let tree = runtime.tree_text();
        assert_eq!(tree.contains("Enter the full path"), !chooser, "{chooser}");
        assert_eq!(tree.contains("Choose files…"), chooser, "{chooser}");
    }
}

#[test]
fn tool_names_follow_the_interface_language() {
    crate::view::i18n::set_lang(Language::Ko);
    assert_eq!(crate::view::text::humanize_tool("run_command"), "명령 실행");
    assert_eq!(crate::view::text::humanize_tool("apply_patch"), "패치 적용");
    crate::view::i18n::set_lang(Language::En);
    assert_eq!(
        crate::view::text::humanize_tool("run_command"),
        "Run command"
    );
    assert_eq!(
        crate::view::text::humanize_tool("my_own_tool"),
        "My own tool"
    );
}

#[test]
fn the_image_description_says_each_thing_once() {
    let root = lumen_core::testutil::short_temp_dir();
    let state = fresh_state(&root, Language::En);
    let fixtures = root.join("ws/crates/lumen-editor/tests/fixtures");
    std::fs::create_dir_all(&fixtures).expect("fixtures dir");
    std::fs::write(
        fixtures.join("tiles.gif"),
        include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/tiles.gif"),
    )
    .expect("write gif");
    let runtime = render_in(state, "viewer-image-anim");
    let note = runtime.state().viewer_image_note().expect("a note");
    assert_eq!(note.matches("animated").count(), 1, "{note}");
}

#[test]
fn a_shortcut_conflict_has_one_cancel() {
    let tree = tree("shortcuts-recording", Language::En);
    assert!(tree.contains("dismiss"), "no pending conflict in the scene");
    assert!(!tree.contains("settings.shortcut.session.new.cancel"));
}

#[test]
fn the_notification_card_names_no_backend() {
    let tree = tree("notification-setup", Language::En);
    for backend in ["osascript", "notify-send", "PowerShell toast"] {
        assert!(!tree.contains(&format!("· {backend}")), "{backend}");
    }
    assert!(!tree.contains("Notifications are now on"));
}

#[test]
fn a_vector_image_fills_the_pane_and_is_rastered_at_its_shown_size() {
    let root = lumen_core::testutil::short_temp_dir();
    let state = fresh_state(&root, Language::En);
    std::fs::create_dir_all(root.join("ws/assets")).expect("assets dir");
    std::fs::write(
        root.join("ws/assets/lumen-mark.svg"),
        include_str!("../../../../../assets/lumen-mark.svg"),
    )
    .expect("write svg");
    let runtime = render_in(state, "viewer-svg");
    assert!(
        runtime.tree_text().contains("viewer.svg"),
        "{:?} {}",
        runtime.state().scene_failure(),
        runtime.tree_text()
    );
    let scale = runtime.state().image_effective_scale();
    assert!(scale > 2.0, "scale {scale}");
    let side = (128.0 * scale).round() as u32;
    assert!(
        side > 1024,
        "the pane asks for more than an icon raster: {side}"
    );
    assert_eq!(
        crate::view::inspector::viewer::svg_raster_size(64.0 * scale, 64.0 * scale),
        (side, side)
    );
}

#[test]
fn a_scene_whose_file_never_opens_reports_why() {
    let root = lumen_core::testutil::short_temp_dir();
    let runtime = render_in(fresh_state(&root, Language::En), "viewer-image-anim");
    let failure = runtime.state().scene_failure().expect("a failure");
    assert!(failure.contains("tiles.gif"), "{failure}");
}

#[test]
fn deleting_a_quick_command_is_drawn_as_destructive() {
    let root = lumen_core::testutil::short_temp_dir();
    let runtime = render_in(fresh_state(&root, Language::En), "quick-delete");
    let destructive = t().destructive;
    let scene = runtime.scene();
    let button = scene
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some("quick.delete.confirm"))
        .expect("confirm button");
    assert!(
        scene
            .rects
            .iter()
            .any(|rect| rect.rect == button.rect && rect.fill == destructive)
    );
}

#[test]
fn long_bot_template_summaries_wrap_instead_of_ending_early() {
    let root = lumen_core::testutil::short_temp_dir();
    let mut state = fresh_state(&root, Language::De);
    state.set_language(crate::state::Lang::De);
    let tree = render_in(state, "dialog-bot-templates")
        .tree_text()
        .to_owned();
    assert!(tree.contains("entfernen."), "{tree}");
}
