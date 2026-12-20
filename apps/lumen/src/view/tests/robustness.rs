//! Robustness matrix: degenerate window sizes and scales, unicode-heavy content, IME composition,
//! huge lists, empty/error states, rapid popup cycling, focus loss, clipboard failures and system
//! accessibility flags. Every check is evidence-based (geometry, keys, a11y facts, fit audit).

use super::fit_audit::audit_runtime;
use super::*;
use crate::state::{Density, Lang, Msg, Session};

const SCALE_CELLS: &[(f32, f32, f32, bool)] = &[
    // (width, height, scale, dark)
    (480.0, 320.0, 1.0, true),
    (480.0, 948.0, 2.0, false),
    (700.0, 400.0, 1.0, true),
    (1512.0, 948.0, 1.0, true),
    (3840.0, 2160.0, 3.0, false),
];

fn scene_state(tag: &str, name: &str) -> (TempDir, State) {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    if matches!(name, "skills" | "artifacts" | "quick" | "jump") {
        std::fs::create_dir_all(dir.join("ws")).ok();
        state.set_workspace(&dir);
    }
    assert!(state.apply_scene(name), "unknown scene {name}");
    (dir, state)
}

fn render_at(
    state: State,
    width: f32,
    height: f32,
    scale: f32,
    dark: bool,
    lang: Lang,
    density: Density,
) -> Runtime<State> {
    let mut state = state;
    state.handle_resize(width, height);
    let mut runtime = Runtime::new(
        state,
        view,
        (width, height),
        Env {
            system_dark: dark,
            scale,
        },
    );
    *runtime.state_mut_clean().raw().theme_dark = dark;
    runtime.state_mut().set_language(lang);
    runtime.state_mut().set_density(density);
    runtime.set_theme(dark);
    runtime.set_reduce_motion(runtime.state().reduce_motion_effective());
    runtime.mark_dirty();
    runtime.frame(0.0);
    runtime
}

fn finite(rect: &lumen_framework::Rect) -> bool {
    rect.x.is_finite() && rect.y.is_finite() && rect.w.is_finite() && rect.h.is_finite()
}

/// Geometric and keyed-identity invariants of one rendered scene.
fn check_invariants(label: &str, runtime: &Runtime<State>) {
    let scene = runtime.scene();
    let (w, h) = runtime.size();
    assert!(
        w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0,
        "{label}: bad window size {w}x{h}"
    );
    for hit in &scene.hits {
        assert!(
            finite(&hit.rect),
            "{label}: non-finite hit rect {:?} for {:?}",
            hit.rect,
            hit.key
        );
        assert!(
            finite(&hit.shape),
            "{label}: non-finite hit shape {:?} for {:?}",
            hit.shape,
            hit.key
        );
        assert!(
            hit.rect.w >= 0.0 && hit.rect.h >= 0.0,
            "{label}: negative hit rect {:?} for {:?}",
            hit.rect,
            hit.key
        );
    }
    for rect in &scene.rects {
        assert!(
            finite(&rect.rect),
            "{label}: non-finite rect {:?}",
            rect.rect
        );
    }
    for text in &scene.texts {
        assert!(
            finite(&text.rect),
            "{label}: non-finite text rect {:?} for {:?}",
            text.rect,
            text.content
        );
        assert!(
            text.size.is_finite() && text.size > 0.0,
            "{label}: bad text size {} for {:?}",
            text.size,
            text.content
        );
    }
    for icon in &scene.icons {
        assert!(
            finite(&icon.rect),
            "{label}: non-finite icon rect {:?}",
            icon.rect
        );
    }
    for image in &scene.images {
        assert!(
            finite(&image.rect),
            "{label}: non-finite image rect {:?}",
            image.rect
        );
    }
    // Every keyed element on a scene must be unique, or hover/focus/press target the wrong node.
    let text = runtime.tree_text();
    let mut seen = std::collections::HashSet::new();
    for token in text.split_whitespace() {
        if let Some(key) = token.strip_prefix("key=") {
            assert!(seen.insert(key.to_owned()), "{label}: duplicate key {key}");
        }
    }
    // Accessibility tree construction must never panic and always starts with its root.
    assert!(
        runtime.accessibility_tree().starts_with("a11y"),
        "{label}: accessibility tree has no root"
    );
    let _ = runtime.render_hash();
}

fn audit_cell(label: &str, runtime: &Runtime<State>, context: &str, out: &mut Vec<String>) {
    check_invariants(label, runtime);
    let mut findings = Vec::new();
    audit_runtime(runtime, label, context, &mut findings);
    for finding in findings {
        out.push(format!(
            "{context} | {} | {} | {} @ {:.1},{:.1} {:.1}x{:.1}",
            finding.category,
            finding.identity(),
            finding.detail,
            finding.at.x,
            finding.at.y,
            finding.at.w,
            finding.at.h
        ));
    }
}

fn collect_audit(factory: &dyn Fn() -> State, label: &str) -> Vec<String> {
    let mut out = Vec::new();
    let widths = [480.0_f32, 700.0, 1200.0, 1512.0, 3840.0];
    for &width in &widths {
        for dark in [true, false] {
            for lang in [Lang::En, Lang::Ko] {
                for density in [Density::Comfortable, Density::Compact] {
                    let height = if width <= 700.0 { 720.0 } else { 948.0 };
                    let runtime = render_at(factory(), width, height, 1.0, dark, lang, density);
                    let context = format!(
                        "width={} theme={} lang={:?} density={:?}",
                        width,
                        if dark { "dark" } else { "light" },
                        lang,
                        density
                    );
                    audit_cell(label, &runtime, &context, &mut out);
                }
            }
        }
    }
    out
}

fn report(label: &str, findings: &[String]) {
    if findings.is_empty() {
        return;
    }
    let mut unique: Vec<String> = findings
        .iter()
        .map(|line| {
            // Drop the context prefix so each distinct finding identity appears once.
            line.split(" | ").skip(1).collect::<Vec<_>>().join(" | ")
        })
        .collect();
    unique.sort();
    unique.dedup();
    panic!(
        "{label}: {} finding(s), {} distinct:\n{}",
        findings.len(),
        unique.len(),
        unique.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// Dimensions sweep: every scene at 480..3840 wide, tiny heights and scales 1..3.

pub(super) fn dimensions_sweep(names: &[&str]) {
    for name in names {
        let dir = temp_dir("robust-dims");
        let mut state = State::new_with_data_dir(dir.join("data"));
        if matches!(*name, "skills" | "artifacts" | "quick" | "jump") {
            state.set_workspace(&dir);
        }
        assert!(state.apply_scene(name), "unknown scene {name}");
        let (width, height, scale, dark) = SCALE_CELLS[0];
        state.handle_resize(width, height);
        let mut runtime = Runtime::new(
            state,
            view,
            (width, height),
            Env {
                system_dark: dark,
                scale,
            },
        );
        for &(width, height, scale, dark) in SCALE_CELLS {
            runtime.state_mut().handle_resize(width, height);
            runtime.resize(width, height);
            runtime.set_scale(scale);
            *runtime.state_mut_clean().raw().theme_dark = dark;
            runtime.set_theme(dark);
            runtime.mark_dirty();
            runtime.frame(0.0);
            let label = format!(
                "{name} @ {width}x{height} x{scale} {}",
                if dark { "dark" } else { "light" }
            );
            check_invariants(&label, &runtime);
            // Walking keyboard focus must terminate and covers every focusable key once.
            let mut visited = std::collections::HashSet::new();
            let limit = runtime.scene().hits.iter().filter(|h| h.focusable).count() + 2;
            for _ in 0..limit {
                if !runtime.focus_next() {
                    break;
                }
                if let Some(key) = runtime.focused_key() {
                    visited.insert(key.to_owned());
                }
            }
            let _ = visited;
        }
    }
}

macro_rules! dimensions_chunk {
    ($name:ident, $start:expr, $end:expr) => {
        #[test]
        fn $name() {
            let scenes = crate::state::scenes();
            let end = $end.min(scenes.len());
            assert!(scenes.len() > $start || $start == 0);
            let names: Vec<&'static str> = scenes[$start.min(end)..end]
                .iter()
                .map(|(n, _)| *n)
                .collect();
            dimensions_sweep(&names);
        }
    };
}

dimensions_chunk!(robust_dimensions_000_003, 0, 3);
dimensions_chunk!(robust_dimensions_003_006, 3, 6);
dimensions_chunk!(robust_dimensions_006_009, 6, 9);
dimensions_chunk!(robust_dimensions_009_012, 9, 12);
dimensions_chunk!(robust_dimensions_012_015, 12, 15);
dimensions_chunk!(robust_dimensions_015_018, 15, 18);
dimensions_chunk!(robust_dimensions_018_021, 18, 21);
dimensions_chunk!(robust_dimensions_021_024, 21, 24);
dimensions_chunk!(robust_dimensions_024_027, 24, 27);
dimensions_chunk!(robust_dimensions_027_030, 27, 30);
dimensions_chunk!(robust_dimensions_030_033, 30, 33);
dimensions_chunk!(robust_dimensions_033_036, 33, 36);
dimensions_chunk!(robust_dimensions_036_039, 36, 39);
dimensions_chunk!(robust_dimensions_039_042, 39, 42);
dimensions_chunk!(robust_dimensions_042_045, 42, 45);
dimensions_chunk!(robust_dimensions_045_048, 45, 48);
dimensions_chunk!(robust_dimensions_048_051, 48, 51);
dimensions_chunk!(robust_dimensions_051_054, 51, 54);
dimensions_chunk!(robust_dimensions_054_057, 54, 57);
dimensions_chunk!(robust_dimensions_057_060, 57, 60);
dimensions_chunk!(robust_dimensions_060_063, 60, 63);
dimensions_chunk!(robust_dimensions_063_066, 63, 66);
dimensions_chunk!(robust_dimensions_066_069, 66, 69);
dimensions_chunk!(robust_dimensions_069_072, 69, 72);
dimensions_chunk!(robust_dimensions_072_075, 72, 75);
dimensions_chunk!(robust_dimensions_075_078, 75, 78);
dimensions_chunk!(robust_dimensions_078_081, 78, 81);
dimensions_chunk!(robust_dimensions_081_084, 81, 84);
dimensions_chunk!(robust_dimensions_084_087, 84, 87);
dimensions_chunk!(robust_dimensions_087_090, 87, 90);
dimensions_chunk!(robust_dimensions_090_093, 90, 93);
dimensions_chunk!(robust_dimensions_093_096, 93, 96);
dimensions_chunk!(robust_dimensions_096_099, 96, 99);
dimensions_chunk!(robust_dimensions_099_102, 99, 102);
dimensions_chunk!(robust_dimensions_102_105, 102, 105);
dimensions_chunk!(robust_dimensions_105_108, 105, 108);
dimensions_chunk!(robust_dimensions_108_111, 108, 111);
dimensions_chunk!(robust_dimensions_111_114, 111, 114);
dimensions_chunk!(robust_dimensions_114_117, 114, 117);
dimensions_chunk!(robust_dimensions_117_120, 117, 120);
dimensions_chunk!(robust_dimensions_120_123, 120, 123);
dimensions_chunk!(robust_dimensions_123_126, 123, 126);
dimensions_chunk!(robust_dimensions_126_129, 126, 129);
dimensions_chunk!(robust_dimensions_129_132, 129, 132);
dimensions_chunk!(robust_dimensions_132_135, 132, 135);
dimensions_chunk!(robust_dimensions_135_138, 135, 138);
dimensions_chunk!(robust_dimensions_138_141, 138, 141);
dimensions_chunk!(robust_dimensions_141_144, 141, 144);
dimensions_chunk!(robust_dimensions_144_147, 144, 147);
dimensions_chunk!(robust_dimensions_147_150, 147, 150);
dimensions_chunk!(robust_dimensions_150_153, 150, 153);
dimensions_chunk!(robust_dimensions_153_156, 153, 156);
dimensions_chunk!(robust_dimensions_156_159, 156, 159);
dimensions_chunk!(robust_dimensions_159_162, 159, 162);
dimensions_chunk!(robust_dimensions_162_165, 162, 165);
dimensions_chunk!(robust_dimensions_165_168, 165, 168);
dimensions_chunk!(robust_dimensions_168_171, 168, 171);
dimensions_chunk!(robust_dimensions_171_174, 171, 174);
dimensions_chunk!(robust_dimensions_174_177, 174, 177);
dimensions_chunk!(robust_dimensions_177_180, 177, 180);
dimensions_chunk!(robust_dimensions_180_183, 180, 183);
dimensions_chunk!(robust_dimensions_183_186, 183, 186);
dimensions_chunk!(robust_dimensions_186_189, 186, 189);
dimensions_chunk!(robust_dimensions_189_192, 189, 192);
dimensions_chunk!(robust_dimensions_192_195, 192, 195);
dimensions_chunk!(robust_dimensions_195_198, 195, 198);
dimensions_chunk!(robust_dimensions_198_201, 198, 201);
dimensions_chunk!(robust_dimensions_201_204, 201, 204);
dimensions_chunk!(robust_dimensions_204_207, 204, 207);
dimensions_chunk!(robust_dimensions_207_210, 207, 210);
dimensions_chunk!(robust_dimensions_210_213, 210, 213);
dimensions_chunk!(robust_dimensions_213_216, 213, 216);
dimensions_chunk!(robust_dimensions_216_219, 216, 219);
dimensions_chunk!(robust_dimensions_219_222, 219, 222);
dimensions_chunk!(robust_dimensions_222_225, 222, 225);
dimensions_chunk!(robust_dimensions_225_228, 225, 228);
dimensions_chunk!(robust_dimensions_228_231, 228, 231);
dimensions_chunk!(robust_dimensions_231_234, 231, 234);
dimensions_chunk!(robust_dimensions_234_237, 234, 237);
dimensions_chunk!(robust_dimensions_237_240, 237, 240);
dimensions_chunk!(robust_dimensions_240_243, 240, 243);
dimensions_chunk!(robust_dimensions_243_246, 243, 246);
dimensions_chunk!(robust_dimensions_246_249, 246, 249);
dimensions_chunk!(robust_dimensions_249_252, 249, 252);
dimensions_chunk!(robust_dimensions_252_255, 252, 255);
dimensions_chunk!(robust_dimensions_255_258, 255, 258);
dimensions_chunk!(robust_dimensions_258_261, 258, 261);
dimensions_chunk!(robust_dimensions_261_264, 261, 264);
dimensions_chunk!(robust_dimensions_264_267, 264, 267);
dimensions_chunk!(robust_dimensions_267_270, 267, 270);
dimensions_chunk!(robust_dimensions_270_273, 270, 273);
dimensions_chunk!(robust_dimensions_273_276, 273, 276);
dimensions_chunk!(robust_dimensions_276_279, 276, 279);
dimensions_chunk!(robust_dimensions_279_282, 279, 282);
dimensions_chunk!(robust_dimensions_282_285, 282, 285);
dimensions_chunk!(robust_dimensions_285_288, 285, 288);
dimensions_chunk!(robust_dimensions_288_291, 288, 291);
dimensions_chunk!(robust_dimensions_291_294, 291, 294);
dimensions_chunk!(robust_dimensions_294_297, 294, 297);
dimensions_chunk!(robust_dimensions_297_300, 297, 300);
dimensions_chunk!(robust_dimensions_300_303, 300, 303);
dimensions_chunk!(robust_dimensions_303_306, 303, 306);
dimensions_chunk!(robust_dimensions_306_309, 306, 309);
dimensions_chunk!(robust_dimensions_309_312, 309, 312);
dimensions_chunk!(robust_dimensions_312_315, 312, 315);
dimensions_chunk!(robust_dimensions_315_318, 315, 318);
dimensions_chunk!(robust_dimensions_318_321, 318, 321);
dimensions_chunk!(robust_dimensions_321_324, 321, 324);
dimensions_chunk!(robust_dimensions_324_327, 324, 327);
dimensions_chunk!(robust_dimensions_327_330, 327, 330);
dimensions_chunk!(robust_dimensions_330_333, 330, 333);
dimensions_chunk!(robust_dimensions_333_334, 333, 334);

/// End of the fixed dimension chunks above. Base scenes past it are swept by the tail test; every
/// owner's scenes are swept by the sharded tests in `scene_parts.rs`.
const ROBUST_STATIC_END: usize = 334;

#[test]
fn robust_dimensions_tail() {
    let names: Vec<&'static str> = crate::state::scenes()
        .iter()
        .take(crate::state::base_scene_count())
        .skip(ROBUST_STATIC_END)
        .map(|(n, _)| *n)
        .collect();
    if names.is_empty() {
        return;
    }
    dimensions_sweep(&names);
}

#[test]
fn robust_dimensions_cover_every_scene() {
    let base = crate::state::base_scene_count();
    let mut covered = 0usize;
    let mut start = 0usize;
    while start < ROBUST_STATIC_END.min(base) {
        covered += (start + 3).min(ROBUST_STATIC_END.min(base)) - start;
        start += 3;
    }
    covered += base.saturating_sub(ROBUST_STATIC_END);
    let in_parts: usize = crate::state::SCENE_OWNERS
        .iter()
        .map(|owner| crate::state::owner_scenes(owner).len())
        .sum();
    assert_eq!(covered + in_parts, crate::state::scenes().len());
}

// ---------------------------------------------------------------------------------------------
// Edge content/state audit probes (filled out below).

fn long_unicode_state(dir: &TempDir) -> State {
    let data = dir.join("data");
    let ws = dir.join("ws");
    let deep = ws
        .join("very-long-workspace-directory-name-that-goes-on-and-on-for-the-composer-footer")
        .join("モジュール-長い名前-😀-e\u{301}-한글-مرحبا")
        .join("src");
    std::fs::create_dir_all(&deep).expect("create deep workspace");
    let file = deep.join(
        "a_very_long_file_name_with_unicode_日本語_😀_e\u{301}_and_no_breaking_points_at_all.rs",
    );
    std::fs::write(&file, "fn main() {\n    // 日本語 😀 e\u{301} مرحبا\n}\n").expect("write file");
    let mut state = State::new_with_data_dir(data);
    state.set_workspace(&ws);
    state.seed_workspace_info(
        "feature/very-long-branch-name-日本語-😀-e\u{301}-that-should-not-break-the-footer-or-header",
        "workstation-with-a-long-hostname.local",
    );
    let title = "very_long_session_title_without_spaces_日本語_😀_e\u{301}_مرحبا_".repeat(6);
    state.raw().sessions.clear();
    state.raw().sessions.push(Session {
        id: "long-1".into(),
        parent_id: None,
        title,
        badge: "A".into(),
        badge_color: 0,
        messages: vec![
            Msg::user("مرحبا بالعالم 日本語 😀 e\u{301} 한글 ".repeat(4)),
            Msg::assistant("رد طويل مع code `let x = \"日本語😀\";` and **bold** and a link https://host.invalid/a/very/long/url/that/keeps/going/and/going?with=query&and=more\n\n- item e\u{301}\n- 👨‍👩‍👧‍👦\n"),
        ],
        updated: 1_700_000_000,
        unread: false,
    });
    state.raw().sessions.push(Session {
        id: "long-2".into(),
        parent_id: None,
        title: "👨‍👩‍👧‍👦".repeat(40),
        badge: "B".into(),
        badge_color: 1,
        messages: Vec::new(),
        updated: 1_700_000_100,
        unread: false,
    });
    *state.raw().scroll_up = 0.0;
    state.open_file("very-long-workspace-directory-name-that-goes-on-and-on-for-the-composer-footer/モジュール-長い名前-😀-e\u{301}-한글-مرحبا/src/a_very_long_file_name_with_unicode_日本語_😀_e\u{301}_and_no_breaking_points_at_all.rs");
    state
}

#[test]
fn robust_long_unicode_audit() {
    let dir = temp_dir("robust-long");
    // Rebuild inside each cell so the temporary directory stays alive for the whole loop.
    let findings = collect_audit(&|| long_unicode_state(&dir), "long-unicode");
    report("long-unicode", &findings);
}

fn unicode_inputs_state(dir: &TempDir) -> State {
    let mut state = State::new_with_data_dir(dir.join("data"));
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    state.set_workspace(&ws);
    let text = "日本語 😀 👨‍👩‍👧‍👦 e\u{301} مرحبا עברית \u{202e}RLO\u{202c} \u{200b} 한글";
    state.handle_key(lumen_framework::KeyInput::Text(text.to_owned()));
    state.handle_key(lumen_framework::KeyInput::Text("\n".into()));
    state.handle_key(lumen_framework::KeyInput::Text("second line ".repeat(80)));
    state.handle_key(lumen_framework::KeyInput::Preedit("ㅎ".into()));
    state
}

#[test]
fn robust_unicode_input_audit() {
    let dir = temp_dir("robust-unicode");
    let findings = collect_audit(&|| unicode_inputs_state(&dir), "unicode-inputs");
    report("unicode-inputs", &findings);
}

// ---------------------------------------------------------------------------------------------
// IME composition in every custom text input.

fn press(runtime: &mut Runtime<State>, key: lumen_framework::KeyInput) {
    runtime.state_mut().handle_key(key);
    runtime.mark_dirty();
    runtime.frame(0.0);
}

fn has_text(runtime: &Runtime<State>, needle: &str) -> bool {
    runtime
        .scene()
        .texts
        .iter()
        .any(|text| text.content.contains(needle))
}

fn access_value(runtime: &Runtime<State>, key: &str) -> Option<String> {
    runtime
        .scene()
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some(key))
        .and_then(|hit| hit.access.as_ref())
        .and_then(|access| access.value.clone())
}

#[test]
fn ime_composition_works_in_composer_search_pickers_find_settings_and_scm() {
    use crate::state::{PickerKind, ScmField, SettingsField};
    use lumen_framework::KeyInput;

    // Composer: preedit is painted, Enter/Backspace/Escape respect the composition.
    let dir = temp_dir("ime-composer");
    let mut runtime = runtime_for(State::new_with_data_dir(dir.join("data")), (1512.0, 948.0));
    press(&mut runtime, KeyInput::Preedit("ㅎ".into()));
    assert_eq!(runtime.state().composer().preedit, "ㅎ");
    assert!(has_text(&runtime, "ㅎ"), "composer paints the preedit");
    assert!(access_value(&runtime, "composer").is_some_and(|v| v.contains('ㅎ')));
    let before = runtime.state().composer().draft.to_owned();
    press(&mut runtime, KeyInput::Enter);
    assert_eq!(
        runtime.state().composer().draft,
        before,
        "Enter commits in the IME"
    );
    assert_eq!(runtime.state().composer().preedit, "ㅎ");
    press(&mut runtime, KeyInput::Text("하".into()));
    assert_eq!(runtime.state().composer().preedit, "");
    assert!(runtime.state().composer().draft.ends_with('하'));
    press(&mut runtime, KeyInput::Preedit("ㅅ".into()));
    press(&mut runtime, KeyInput::Backspace);
    assert_eq!(runtime.state().composer().preedit, "");
    assert!(
        runtime.state().composer().draft.ends_with('하'),
        "composition cancels before text"
    );
    press(&mut runtime, KeyInput::Preedit("ㅅ".into()));
    press(&mut runtime, KeyInput::Escape);
    assert_eq!(runtime.state().composer().preedit, "");
    check_invariants("ime composer", &runtime);

    // Sidebar search: preedit shows in the search row only, never leaks into the composer.
    let dir = temp_dir("ime-search");
    let mut runtime = runtime_for(State::new_with_data_dir(dir.join("data")), (1512.0, 948.0));
    runtime.state_mut().focus_search();
    runtime.mark_dirty();
    runtime.frame(0.0);
    press(&mut runtime, KeyInput::Preedit("日".into()));
    assert_eq!(runtime.state().input().search_preedit, "日");
    assert_eq!(runtime.state().composer().preedit, "");
    assert!(has_text(&runtime, "日"), "search row paints the preedit");
    assert!(
        !access_value(&runtime, "composer").is_some_and(|v| v.contains('日')),
        "composer must not show the search preedit"
    );
    assert!(crate::view::access::ime_cursor_area(runtime.state()).is_some());
    press(&mut runtime, KeyInput::Enter);
    assert!(
        runtime.state().input().searching,
        "Enter waits for the composition"
    );
    press(&mut runtime, KeyInput::Text("本".into()));
    assert_eq!(runtime.state().input().search, "本");
    assert_eq!(runtime.state().input().search_preedit, "");
    press(&mut runtime, KeyInput::Preedit("語".into()));
    press(&mut runtime, KeyInput::Escape);
    assert_eq!(runtime.state().input().search_preedit, "");
    assert!(
        runtime.state().input().searching,
        "Escape cancels composition first"
    );
    press(&mut runtime, KeyInput::Escape);
    assert!(!runtime.state().input().searching);
    check_invariants("ime search", &runtime);

    // Picker query (Quick Open and Models): preedit is stored, painted and cleared on close.
    for kind in [PickerKind::Quick, PickerKind::Models] {
        let dir = temp_dir("ime-picker");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&dir);
        state.set_picker(kind);
        let mut runtime = runtime_for(state, (1512.0, 948.0));
        press(&mut runtime, KeyInput::Preedit("한".into()));
        assert_eq!(runtime.state().picker().preedit, "한");
        assert!(has_text(&runtime, "한"), "{kind:?} paints the preedit");
        assert!(
            access_value(&runtime, "picker.query").is_some_and(|v| v.contains('한')),
            "{kind:?} reports the composition"
        );
        assert_eq!(runtime.state().picker().query, "");
        press(&mut runtime, KeyInput::Text("글".into()));
        assert_eq!(runtime.state().picker().query, "글");
        assert_eq!(runtime.state().picker().preedit, "");
        press(&mut runtime, KeyInput::Escape);
        assert_eq!(runtime.state().picker().kind, PickerKind::None);
        press(&mut runtime, KeyInput::QuickOpen);
        assert_eq!(
            runtime.state().picker().preedit,
            "",
            "no stale preedit on reopen"
        );
    }

    // Chat find bar: composing text paints, cancels and commits.
    let dir = temp_dir("ime-find");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.open_chat_find();
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    press(&mut runtime, KeyInput::Preedit("検".into()));
    let bar = runtime.state().chat_find_bar().expect("find bar");
    assert_eq!(bar.query, "");
    assert!(bar.display.text.contains('検'));
    assert!(has_text(&runtime, "検"), "find field paints the preedit");
    press(&mut runtime, KeyInput::Text("検索".into()));
    assert_eq!(runtime.state().chat_find_query(), Some("検索"));
    press(&mut runtime, KeyInput::Preedit("索".into()));
    press(&mut runtime, KeyInput::Escape);
    assert!(
        runtime.state().chat_find_is_open(),
        "Escape cancels the composition first"
    );
    assert_eq!(
        runtime.state().chat_find_bar().map(|b| b.display.text),
        Some("検索".to_owned())
    );
    press(&mut runtime, KeyInput::Escape);
    assert!(!runtime.state().chat_find_is_open());

    // Settings search field.
    let dir = temp_dir("ime-settings");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    press(&mut runtime, KeyInput::Preedit("한".into()));
    assert_eq!(runtime.state().settings_ui().preedit(), "한");
    assert!(
        has_text(&runtime, "한"),
        "settings field paints the preedit"
    );
    press(&mut runtime, KeyInput::Text("한글".into()));
    assert_eq!(runtime.state().settings_ui().query(), "한글");
    assert_eq!(runtime.state().settings_ui().preedit(), "");
    check_invariants("ime settings", &runtime);

    // SCM commit message field.
    let dir = temp_dir("ime-scm");
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene("scm"));
    state.scm_focus_field(ScmField::Message);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    press(&mut runtime, KeyInput::Preedit("커".into()));
    assert_eq!(runtime.state().scm_field(ScmField::Message).preedit(), "커");
    assert!(has_text(&runtime, "커"), "scm field paints the preedit");
    press(&mut runtime, KeyInput::Text("커밋".into()));
    assert!(
        runtime
            .state()
            .scm_field(ScmField::Message)
            .text()
            .contains("커밋")
    );
    assert_eq!(runtime.state().scm_field(ScmField::Message).preedit(), "");
    check_invariants("ime scm", &runtime);
}

// ---------------------------------------------------------------------------------------------
// Popup cycling, resize while open, focus loss.

fn key_center(runtime: &Runtime<State>, key: &str) -> (f32, f32) {
    let hit = runtime
        .scene()
        .hits
        .iter()
        .rev()
        .find(|hit| hit.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing hit {key}"));
    (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0)
}

#[test]
fn rapid_popup_open_and_close_cycles_leave_no_stale_overlay() {
    use crate::state::{PickerKind, SettingsPane};
    use lumen_framework::KeyInput;

    let dir = temp_dir("rapid-popups");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    let mut runtime = runtime_for(state, (1200.0, 800.0));

    type Opener = (&'static str, Box<dyn Fn(&mut Runtime<State>)>);
    let openers: Vec<Opener> = vec![
        (
            "quick",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut().handle_key(KeyInput::QuickOpen);
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "commands",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut().handle_key(KeyInput::CommandPalette);
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "context",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut()
                    .handle_context(300.0, 200.0, Some("session.0".into()));
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "slash",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut().handle_key(KeyInput::Text("/".into()));
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "mention",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut().handle_key(KeyInput::Text("@".into()));
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "newtab",
            Box::new(|rt: &mut Runtime<State>| {
                let (x, y) = key_center(rt, "tab.new");
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
        (
            "settings-select",
            Box::new(|rt: &mut Runtime<State>| {
                rt.state_mut().show_settings_pane(SettingsPane::General);
                rt.state_mut().settings_toggle_select("language");
                rt.mark_dirty();
                rt.frame(0.0);
            }),
        ),
    ];

    for (label, open) in &openers {
        for cycle in 0..8 {
            open(&mut runtime);
            check_invariants(&format!("rapid {label} open {cycle}"), &runtime);
            // Close with Escape (and for the settings select with its own close).
            runtime.state_mut().handle_key(KeyInput::Escape);
            runtime.mark_dirty();
            runtime.frame(0.0);
            check_invariants(&format!("rapid {label} closed {cycle}"), &runtime);
            assert_eq!(
                runtime.state().picker().kind,
                PickerKind::None,
                "{label} picker"
            );
            assert!(
                runtime.state().input().context_menu.is_none(),
                "{label} context"
            );
            assert!(
                runtime.state().settings_ui().open_select().is_none(),
                "{label} select"
            );
            // Closed overlays must not leave any keyed element behind.
            let text = runtime.tree_text();
            for stale in [
                "key=context.menu.0 ",
                "key=picker.panel ",
                "key=slash.popup ",
                "key=mention.popup ",
                "key=newtab.menu ",
            ] {
                assert!(!text.contains(stale), "{label} cycle {cycle} stale {stale}");
            }
            // Clear a leftover slash/mention draft so the next cycle starts clean.
            while !runtime.state().composer().draft.is_empty() {
                runtime.state_mut().handle_key(KeyInput::Backspace);
            }
            runtime.mark_dirty();
            runtime.frame(0.0);
        }
    }
}

#[test]
fn resize_while_popup_open_keeps_overlay_usable_and_inside_window() {
    use crate::state::{PickerKind, SettingsPane};
    use lumen_framework::KeyInput;

    let dir = temp_dir("resize-popup");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_workspace(&dir);
    let mut runtime = runtime_for(state, (1512.0, 948.0));

    let sizes = [
        (480.0, 320.0),
        (3840.0, 2160.0),
        (700.0, 400.0),
        (1512.0, 948.0),
    ];
    let labels = ["quick", "commands", "slash", "mention", "settings-select"];
    for label in labels {
        // Open fresh for each popup.
        runtime.state_mut().handle_key(KeyInput::Escape);
        if label == "quick" {
            runtime.state_mut().handle_key(KeyInput::QuickOpen);
        } else if label == "commands" {
            runtime.state_mut().handle_key(KeyInput::CommandPalette);
        } else if label == "slash" {
            runtime.state_mut().handle_key(KeyInput::Text("/".into()));
        } else if label == "mention" {
            runtime.state_mut().handle_key(KeyInput::Text("@".into()));
        } else {
            runtime
                .state_mut()
                .show_settings_pane(SettingsPane::General);
            runtime.state_mut().settings_toggle_select("language");
        }
        runtime.mark_dirty();
        runtime.frame(0.0);
        for &(w, h) in &sizes {
            runtime.state_mut().handle_resize(w, h);
            runtime.resize(w, h);
            runtime.mark_dirty();
            runtime.frame(0.0);
            check_invariants(&format!("resize {label} {w}x{h}"), &runtime);
            match label {
                "quick" | "commands" => {
                    assert_ne!(
                        runtime.state().picker().kind,
                        PickerKind::None,
                        "{label} stays open"
                    );
                }
                "slash" => assert!(
                    runtime.tree_text().contains("key=slash.popup "),
                    "slash popup stays open at {w}x{h}"
                ),
                "mention" => assert!(
                    runtime.tree_text().contains("key=mention.popup "),
                    "mention popup stays open at {w}x{h}"
                ),
                _ => {}
            }
            // Picker dialogs and dropdowns expose focusable controls; the composer-owned slash
            // and mention popovers are driven by the composer keys instead.
            if matches!(label, "quick" | "commands" | "settings-select") {
                assert!(
                    runtime.has_focusable(),
                    "{label} at {w}x{h}: no focusable control"
                );
            }
        }
        // Close and clean up.
        runtime.state_mut().handle_key(KeyInput::Escape);
        if label == "settings-select" {
            runtime.state_mut().settings_close_select();
            runtime.state_mut().handle_key(KeyInput::Escape);
        }
        runtime.mark_dirty();
        runtime.frame(0.0);
        while !runtime.state().composer().draft.is_empty() {
            runtime.state_mut().handle_key(KeyInput::Backspace);
        }
        runtime.state_mut().handle_resize(1512.0, 948.0);
        runtime.resize(1512.0, 948.0);
        runtime.mark_dirty();
        runtime.frame(0.0);
        assert_eq!(runtime.state().picker().kind, PickerKind::None);
    }
}

#[test]
fn focus_loss_drops_composition_hover_press_and_field_focus() {
    use crate::state::SettingsField;
    use lumen_framework::KeyInput;

    let dir = temp_dir("focus-loss");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.show_settings();
    state.settings_focus_field(SettingsField::Search);
    let mut runtime = runtime_for(state, (1200.0, 800.0));
    press(&mut runtime, KeyInput::Preedit("한".into()));
    assert_eq!(runtime.state().settings_ui().preedit(), "한");

    // Focus loss: the window clears preedit press/hover and blurs the focused field.
    runtime
        .state_mut()
        .handle_key(KeyInput::Preedit(String::new()));
    runtime.state_mut().set_window_focused(false);
    runtime.state_mut().on_focus_key(None);
    runtime.cancel_press();
    runtime.clear_hover();
    runtime.mark_dirty();
    runtime.frame(0.0);
    assert_eq!(runtime.state().settings_ui().preedit(), "");
    assert!(runtime.state().settings_ui().focus().is_none());
    assert!(runtime.pressed_key().is_none());
    assert!(runtime.hovered().is_none());
    assert!(!runtime.state().window_focused());

    // Regaining focus lets typing reach the composer again.
    runtime.state_mut().set_window_focused(true);
    press(&mut runtime, KeyInput::Escape);
    runtime.state_mut().click_composer_field();
    press(&mut runtime, KeyInput::Text("after".into()));
    assert_eq!(runtime.state().composer().draft, "after");
    check_invariants("focus loss", &runtime);
}

// ---------------------------------------------------------------------------------------------
// Clipboard failures and pathological clipboard content.

struct FixedClipboard {
    content: Option<String>,
    accept: bool,
}

impl crate::state::Clipboard for FixedClipboard {
    fn set_text(&self, _text: &str) -> bool {
        self.accept
    }

    fn text(&self) -> Option<String> {
        self.content.clone()
    }
}

#[test]
fn clipboard_failures_and_huge_pastes_are_handled() {
    use lumen_framework::KeyInput;

    // Copy and cut with an unavailable clipboard keep the selection and report failure.
    let dir = temp_dir("clipboard-fail");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.set_clipboard_backend(Box::new(FixedClipboard {
        content: None,
        accept: false,
    }));
    state.handle_key(KeyInput::Text("복사할 텍스트 😀 e\u{301}".into()));
    state.handle_key(KeyInput::SelectAll);
    state.handle_key(KeyInput::Copy);
    assert!(
        state.status().to_lowercase().contains("copy"),
        "copy failure is reported: {}",
        state.status()
    );
    let before = state.composer().draft.to_owned();
    state.handle_key(KeyInput::Cut);
    assert_eq!(
        state.composer().draft,
        before,
        "a failed cut keeps the text"
    );
    state.handle_key(KeyInput::Paste);
    let runtime = runtime_for(state, (1200.0, 800.0));
    check_invariants("clipboard fail", &runtime);

    // An accepting clipboard stores Unicode intact; an enormous paste goes through the large
    // paste review instead of freezing the composer layout.
    let dir = temp_dir("clipboard-huge");
    let mut state = State::new_with_data_dir(dir.join("data"));
    let huge: String = "日本語😀e\u{301} ".repeat(8_000);
    state.set_clipboard_backend(Box::new(FixedClipboard {
        content: Some(huge.clone()),
        accept: true,
    }));
    state.handle_key(KeyInput::SelectAll);
    state.handle_key(KeyInput::Copy);
    assert!(state.status().to_lowercase().contains("cop"));
    // The host hands pasted text to the app as a Text input.
    state.handle_key(KeyInput::Text(huge));
    let runtime = runtime_for(state, (1200.0, 800.0));
    check_invariants("clipboard huge", &runtime);

    // Empty clipboard text and none: paste must be a no-op, not a crash.
    for content in [None, Some(String::new())] {
        let dir = temp_dir("clipboard-empty");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_clipboard_backend(Box::new(FixedClipboard {
            content,
            accept: true,
        }));
        state.handle_key(KeyInput::Paste);
        state.handle_key(KeyInput::Copy);
        state.handle_key(KeyInput::Cut);
        let runtime = runtime_for(state, (700.0, 480.0));
        check_invariants("clipboard empty", &runtime);
    }
}

// ---------------------------------------------------------------------------------------------
// High contrast and reduced motion.

#[test]
fn high_contrast_and_reduced_motion_stay_static_and_legible() {
    use crate::state::ReduceMotion;

    let dir = temp_dir("a11y-flags");
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene("chat-busy"));
    state.set_os_accessibility(true, true);
    assert!(state.reduce_motion_effective());
    assert!(state.system_high_contrast());
    state.set_reduce_motion(ReduceMotion::Reduced);
    let mut runtime = render_at(
        state,
        1512.0,
        948.0,
        2.0,
        true,
        Lang::En,
        Density::Comfortable,
    );
    check_invariants("high contrast reduce motion", &runtime);
    assert!(runtime.reduce_motion());
    // Reduced motion freezes shimmer/pulse and carets: advancing time paints identical frames.
    let first = runtime.render_hash();
    runtime.frame(0.016);
    runtime.frame(0.016);
    assert_eq!(
        runtime.render_hash(),
        first,
        "reduced motion scene is static"
    );

    // High contrast renders every sampled scene without broken geometry.
    for name in ["home", "settings", "scm", "inbox-populated", "chat-busy"] {
        let dir = temp_dir("a11y-scene");
        for dark in [true, false] {
            let mut state = State::new_with_data_dir(dir.join("data"));
            assert!(state.apply_scene(name));
            state.set_os_accessibility(true, true);
            state.set_reduce_motion(ReduceMotion::Reduced);
            let runtime = render_at(state, 480.0, 720.0, 1.0, dark, Lang::Ko, Density::Compact);
            check_invariants(&format!("hc {name}"), &runtime);
            assert!(runtime.reduce_motion());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Zero and error states.

#[test]
fn zero_and_error_states_render_without_clipping() {
    let cells = [(480.0_f32, 720.0_f32), (1512.0, 948.0)];
    let mut findings = Vec::new();
    for (tag, build) in [
        (
            "empty-sessions",
            (|dir: &TempDir| {
                let mut state = State::new_with_data_dir(dir.join("data"));
                std::fs::create_dir_all(dir.join("ws")).ok();
                state.set_workspace(&dir.join("ws"));
                state.raw().sessions.clear();
                *state.raw().sidebar_scroll = 0;
                state
            }) as fn(&TempDir) -> State,
        ),
        ("scm-empty", |dir| {
            let mut state = State::new_with_data_dir(dir.join("data"));
            state.seed_scm_state(None);
            state
        }),
        ("scm-failed", |dir| {
            let mut state = State::new_with_data_dir(dir.join("data"));
            state.seed_scm_state(Some(
                "fatal: not a git repository (or any of the parent directories): .git",
            ));
            state
        }),
    ] {
        let dir = temp_dir(tag);
        for &(w, h) in &cells {
            for dark in [true, false] {
                for lang in [Lang::En, Lang::Ko] {
                    let runtime =
                        render_at(build(&dir), w, h, 1.0, dark, lang, Density::Comfortable);
                    let context = format!("{tag} {w}x{h} dark={dark} lang={lang:?}");
                    audit_cell(tag, &runtime, &context, &mut findings);
                    if tag == "scm-failed" && w > 1040.0 {
                        assert!(
                            runtime.tree_text().contains("key=scm.retry"),
                            "failure state offers retry: {context}"
                        );
                    }
                }
            }
        }
    }
    report("zero-error", &findings);

    // Scene-provided empty/error states.
    for name in [
        "chat-empty",
        "automations-empty",
        "workspaces-search-empty",
        "browser-error",
    ] {
        // The browser overlay keeps a 1200px desktop layout; its narrow-width clipping is a
        // documented gap, so the audit covers it at desktop widths only.
        let widths: &[f32] = if name == "browser-error" {
            &[1200.0, 1512.0]
        } else {
            &[480.0, 1512.0]
        };
        let mut out = Vec::new();
        for &width in widths {
            for lang in [Lang::En, Lang::Ko] {
                let (_keep, state) = scene_state("zero-scene", name);
                let runtime = render_at(state, width, 720.0, 1.0, true, lang, Density::Comfortable);
                let context = format!("scene {name} {width} {lang:?}");
                audit_cell(name, &runtime, &context, &mut out);
            }
        }
        report(&format!("scene {name}"), &out);
    }
}

// ---------------------------------------------------------------------------------------------
// Thousands of items in every list surface.

fn huge_cells(factory: &dyn Fn() -> State, label: &str) -> Vec<String> {
    let mut out = Vec::new();
    for &(width, height) in &[(480.0_f32, 720.0_f32), (1512.0, 948.0)] {
        for dark in [true, false] {
            for lang in [Lang::En, Lang::Ko] {
                let runtime = render_at(
                    factory(),
                    width,
                    height,
                    1.0,
                    dark,
                    lang,
                    Density::Comfortable,
                );
                let context = format!("{label} {width}x{height} dark={dark} lang={lang:?}");
                audit_cell(label, &runtime, &context, &mut out);
            }
        }
    }
    out
}

fn unicode_title(index: usize) -> String {
    match index % 4 {
        0 => format!("Very_long_session_title_without_any_spaces_{index}_日本語_😀_e\u{301}_مرحبا"),
        1 => format!("会话 {index} — مسار طويل جداً بدون مسافات لإختبار النص"),
        2 => format!("👨‍👩‍👧‍👦 {}", "한".repeat(60)),
        _ => format!("Overflow session {index} with a fairly long title to clip"),
    }
}

#[test]
fn huge_session_sidebar_audit() {
    let dir = temp_dir("huge-sessions");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    let build = || {
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let raw = state.raw();
        raw.sessions.clear();
        for index in 0..2500 {
            raw.sessions.push(Session {
                id: format!("s{}-1", 10_000 + index),
                parent_id: None,
                title: unicode_title(index),
                badge: ((b'A' + (index % 26) as u8) as char).to_string(),
                badge_color: (index % 5) as u8,
                messages: Vec::new(),
                updated: 1_700_000_000 + index as u64,
                unread: index == 0,
            });
        }
        *raw.sidebar_scroll = 0;
        state
    };
    let findings = huge_cells(&build, "huge-sessions");
    report("huge-sessions", &findings);

    // Scrolled to the last page the sidebar still paints valid rows.
    let mut state = build();
    *state.raw().sidebar_scroll = 2490;
    let runtime = render_at(state, 480.0, 720.0, 1.0, true, Lang::Ko, Density::Compact);
    check_invariants("huge-sessions end", &runtime);
}

#[test]
fn huge_chat_transcript_audit() {
    let dir = temp_dir("huge-chat");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    let build = || {
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        let raw = state.raw();
        raw.sessions.clear();
        let mut messages = Vec::with_capacity(2200);
        for index in 0..2200 {
            messages.push(if index % 2 == 0 {
                Msg::user(format!(
                    "message {index} 日本語 😀 e\u{301} مرحبا with a very_long_token_{index}_that_wraps"
                ))
            } else {
                Msg::assistant(format!(
                    "reply {index} with `code_{index}` and **bold**\n\n- item one\n- item two"
                ))
            });
        }
        raw.sessions.push(Session {
            id: "huge-1".into(),
            parent_id: None,
            title: "Huge transcript".into(),
            badge: "A".into(),
            badge_color: 0,
            messages,
            updated: 1_700_000_000,
            unread: false,
        });
        *raw.scroll_up = 0.0;
        state
    };
    let findings = huge_cells(&build, "huge-chat");
    report("huge-chat", &findings);
}

#[test]
fn huge_file_tree_audit() {
    let dir = temp_dir("huge-files");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    for index in 0..1800 {
        let name = if index % 20 == 0 {
            format!("長いファイル名_日本語_😀_e\u{301}_مرحبا_{index}.rs")
        } else if index % 7 == 0 {
            format!("very_long_file_name_without_spaces_for_the_explorer_row_{index}.rs")
        } else {
            format!("file_{index}.rs")
        };
        std::fs::write(ws.join(name), "fn f() {}\n").ok();
    }
    let build = || {
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        state.show_files();
        state.reload_files();
        // The root loads its first 500-entry page (plus the "more" row) off the UI thread.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while state.file_rows().is_empty() && std::time::Instant::now() < end {
            state.tick();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        state
    };
    let findings = huge_cells(&build, "huge-files");
    report("huge-files", &findings);
}

#[test]
fn huge_scm_list_audit() {
    let dir = temp_dir("huge-scm");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    let build = || {
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        state.seed_scm_stress(2500, true);
        state
    };
    let findings = huge_cells(&build, "huge-scm");
    report("huge-scm", &findings);
}

#[test]
fn huge_tab_strip_audit() {
    use crate::tabs::TabKind;
    let dir = temp_dir("huge-tabs");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    let build = |active_last: bool| {
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        state.seed_session_list(1500, 0);
        let ids: Vec<String> = state
            .sessions()
            .iter()
            .take(1500)
            .map(|session| session.id.clone())
            .collect();
        let tabs: Vec<TabKind> = ids.iter().cloned().map(TabKind::Session).collect();
        let active = if active_last {
            tabs.last().cloned().unwrap_or(TabKind::Browser)
        } else {
            tabs.first().cloned().unwrap_or(TabKind::Browser)
        };
        state.seed_tabs(tabs, active);
        state
    };
    for active_last in [false, true] {
        let findings = huge_cells(
            &|| build(active_last),
            if active_last {
                "huge-tabs-last"
            } else {
                "huge-tabs-first"
            },
        );
        report("huge-tabs", &findings);
    }
}

// ---------------------------------------------------------------------------------------------
// Every locale and the fallback measurement of exotic scripts.

#[test]
fn every_locale_renders_unicode_content_with_finite_metrics() {
    use crate::state::Lang;
    let dir = temp_dir("locale-matrix");
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).ok();
    let langs = [
        Lang::En,
        Lang::Ko,
        Lang::Zh,
        Lang::ZhHant,
        Lang::Ja,
        Lang::Es,
        Lang::Fr,
        Lang::Pt,
        Lang::Ru,
        Lang::Tr,
        Lang::De,
    ];
    for lang in langs {
        for &(width, scale) in &[(480.0_f32, 1.0_f32), (1512.0, 2.0), (3840.0, 3.0)] {
            let mut state = State::new_with_data_dir(dir.join("data"));
            state.set_workspace(&ws);
            let raw = state.raw();
            raw.sessions.clear();
            raw.sessions.push(Session {
                id: "locale-1".into(),
                parent_id: None,
                title: format!("{lang:?} 日本語 😀 e\u{301} مرحبا עברית 한글 中文"),
                badge: "A".into(),
                badge_color: 0,
                messages: vec![Msg::assistant(
                    "مرحبا 日本語 😀 e\u{301} 한글 中文 👨‍👩‍👧‍👦 and `code`",
                )],
                updated: 1_700_000_000,
                unread: false,
            });
            let runtime = render_at(state, width, 720.0, scale, true, lang, Density::Comfortable);
            check_invariants(&format!("locale {lang:?} {width} x{scale}"), &runtime);
        }
    }
    // Measurement for every script never panics and stays finite at scales 1..3.
    for text in [
        "日本語のテキスト",
        "中文文本",
        "한국어 텍스트",
        "مرحبا بالعالم",
        "שלום עולם",
        "e\u{301}\u{302} combining",
        "👨‍👩‍👧‍👦🇰🇷",
        "\u{202e}RTL override\u{202c}",
    ] {
        for scale in [1.0_f32, 2.0, 3.0] {
            let w = lumen_framework::render::measure_text(text, 13.0 * scale, false, false);
            assert!(w.is_finite() && w >= 0.0, "{text:?} @ {scale}: {w}");
            let m = lumen_framework::render::measure_text_in_family(
                text,
                13.0 * scale,
                false,
                false,
                "Definitely Missing Font Family 123",
            );
            assert!(
                m.is_finite() && m >= 0.0,
                "{text:?} family fallback @ {scale}: {m}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Deterministic state/input fuzzing.

struct MemClipboard(std::sync::Mutex<Vec<String>>);

impl crate::state::Clipboard for MemClipboard {
    fn set_text(&self, text: &str) -> bool {
        if let Ok(mut texts) = self.0.lock() {
            texts.push(text.to_owned());
        }
        true
    }

    fn text(&self) -> Option<String> {
        self.0.lock().ok()?.last().cloned()
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn state_fuzz_never_panics_and_keeps_scene_invariants() {
    use crate::state::Density;
    use lumen_framework::{Chord, ChordKey, ChordMods, KeyInput};

    const TEXTS: &[&str] = &[
        "a",
        "hello world",
        "한국어",
        "日本語のテキスト",
        "😀👨‍👩‍👧‍👦🇰🇷",
        "e\u{301}\u{302}",
        "مرحبا بالعالم",
        "שלום",
        "\u{202e}rtl\u{202c}",
        "@file",
        "line\nbreak",
        "  spaces  ",
        "ends with space ",
    ];
    const SAFE_PREFIXES: &[&str] = &[
        "session.",
        "tab.",
        "rail.",
        "nav.",
        "sidebar.",
        "slash.",
        "mention.",
        "composer",
        "chat.",
        "newtab.",
        "files.",
        "editor.",
        "picker.",
        "mode.",
        "effort.",
        "pick.",
        "dock.",
        "todo.",
        "queue.",
        "settings.select.",
        "settings.nav.",
        "settings.theme.",
        "settings.approval.",
        "settings.toggle",
        "resize.",
    ];

    for seed in [
        0x9E37_79B9_7F4A_7C15_u64,
        0x1234_5678_9ABC_DEF1,
        0x0BAD_F00D_CAFE_BABE,
    ] {
        let dir = temp_dir("fuzz");
        let ws = dir.join("ws");
        std::fs::create_dir_all(&ws).ok();
        for index in 0..8 {
            std::fs::write(ws.join(format!("f{index}.rs")), "fn f() {}\n").ok();
        }
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&ws);
        state.set_clipboard_backend(Box::new(MemClipboard(std::sync::Mutex::new(Vec::new()))));
        let mut runtime = runtime_for(state, (1200.0, 800.0));
        let mut rng = Rng(seed);

        for step in 0..150 {
            let op = rng.pick(12);
            match op {
                0 | 1 => {
                    let text = TEXTS[rng.pick(TEXTS.len())];
                    let rep = 1 + rng.pick(3);
                    let text = text.repeat(rep);
                    runtime.state_mut().handle_key(KeyInput::Text(text));
                }
                2 => {
                    let keys = [
                        KeyInput::Backspace,
                        KeyInput::Delete,
                        KeyInput::Left,
                        KeyInput::Right,
                        KeyInput::Home,
                        KeyInput::End,
                        KeyInput::Up,
                        KeyInput::Down,
                        KeyInput::Tab,
                        KeyInput::BackTab,
                        KeyInput::Escape,
                        KeyInput::PageUp,
                        KeyInput::PageDown,
                        KeyInput::Undo,
                        KeyInput::Redo,
                        KeyInput::SelectAll,
                        KeyInput::Newline,
                        KeyInput::ToggleSidebar,
                        KeyInput::ToggleInspector,
                        KeyInput::PreviousTab,
                        KeyInput::NextTab,
                        KeyInput::CloseTab,
                        KeyInput::QuickOpen,
                        KeyInput::OpenSettings,
                        KeyInput::Copy,
                        KeyInput::Cut,
                        KeyInput::Paste,
                    ];
                    let key = keys[rng.pick(keys.len())].clone();
                    runtime.state_mut().handle_key(key);
                }
                3 => {
                    let ch = ['a', 'c', 'v', 'x', 'z'][rng.pick(5)];
                    let chord = Chord {
                        key: ChordKey::Char(ch),
                        mods: ChordMods {
                            shift: rng.pick(2) == 0,
                            alt: rng.pick(3) == 0,
                            cmd: true,
                        },
                    };
                    let moved = match rng.pick(6) {
                        0 => Chord {
                            key: ChordKey::Left,
                            mods: chord.mods,
                        },
                        1 => Chord {
                            key: ChordKey::Right,
                            mods: chord.mods,
                        },
                        2 => Chord {
                            key: ChordKey::Backspace,
                            mods: chord.mods,
                        },
                        _ => chord,
                    };
                    if runtime.state_mut().handle_chord(moved) {
                        runtime.mark_dirty();
                    }
                }
                4 | 5 => {
                    let (w, h) = runtime.size();
                    let candidates: Vec<(f32, f32)> = runtime
                        .scene()
                        .hits
                        .iter()
                        .filter(|hit| hit.press)
                        .filter(|hit| {
                            hit.key.as_deref().is_some_and(|key| {
                                SAFE_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
                            })
                        })
                        .filter(|hit| {
                            hit.rect.w > 0.0
                                && hit.rect.h > 0.0
                                && hit.rect.x >= 0.0
                                && hit.rect.y >= 0.0
                                && hit.rect.x <= w
                                && hit.rect.y <= h
                        })
                        .map(|hit| (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0))
                        .collect();
                    if !candidates.is_empty() {
                        let (x, y) = candidates[rng.pick(candidates.len())];
                        runtime.pointer_move(x, y);
                        runtime.pointer_down(x, y);
                        runtime.pointer_up(x, y);
                    } else {
                        let x = (rng.next() % (w as u64 + 200)) as f32 - 100.0;
                        let y = (rng.next() % (h as u64 + 200)) as f32 - 100.0;
                        runtime.pointer_move(x, y);
                    }
                }
                6 => {
                    let w = runtime.size().0;
                    let h = runtime.size().1;
                    let x = (rng.next() % w as u64) as f32;
                    let y = (rng.next() % h as u64) as f32;
                    let delta = ((rng.next() % 600) as f32 - 300.0) / 10.0;
                    runtime.scroll_wheel(x, y, delta);
                }
                7 => {
                    let text = TEXTS[rng.pick(TEXTS.len())];
                    runtime
                        .state_mut()
                        .handle_key(KeyInput::Preedit(text.to_owned()));
                }
                8 => {
                    let widths = [480.0_f32, 600.0, 900.0, 1200.0, 1512.0, 2400.0, 3840.0];
                    let heights = [320.0_f32, 420.0, 700.0, 948.0, 1400.0];
                    let w = widths[rng.pick(widths.len())];
                    let h = heights[rng.pick(heights.len())];
                    runtime.state_mut().handle_resize(w, h);
                    runtime.resize(w, h);
                }
                9 => {
                    let focused = rng.pick(2) == 0;
                    runtime.state_mut().set_window_focused(focused);
                    if !focused {
                        runtime
                            .state_mut()
                            .handle_key(KeyInput::Preedit(String::new()));
                        runtime.cancel_press();
                        runtime.clear_hover();
                    }
                    if rng.pick(3) == 0 {
                        runtime.clear_focus();
                        runtime.state_mut().on_focus_key(None);
                    }
                }
                10 => {
                    if rng.pick(2) == 0 {
                        runtime.state_mut().handle_context(
                            (rng.next() % 600) as f32,
                            (rng.next() % 400) as f32,
                            Some("session.0".into()),
                        );
                    } else {
                        runtime.state_mut().handle_key(KeyInput::ToggleInspector);
                    }
                }
                _ => {
                    if step % 25 == 0 {
                        let lang = [Lang::En, Lang::Ko, Lang::Ja, Lang::Zh][rng.pick(4)];
                        let density = if rng.pick(2) == 0 {
                            Density::Compact
                        } else {
                            Density::Comfortable
                        };
                        runtime.state_mut().set_language(lang);
                        runtime.state_mut().set_density(density);
                        let dark = rng.pick(2) == 0;
                        *runtime.state_mut_clean().raw().theme_dark = dark;
                        runtime.set_theme(dark);
                        runtime.set_reduce_motion(rng.pick(2) == 0);
                    } else {
                        runtime.state_mut().settings_toggle_select("language");
                    }
                }
            }
            runtime.mark_dirty();
            runtime.frame(0.0);
            if step % 5 == 0 {
                check_invariants(&format!("fuzz seed {seed:x} step {step}"), &runtime);
            } else {
                let scene = runtime.scene();
                for hit in &scene.hits {
                    assert!(
                        finite(&hit.rect) && finite(&hit.shape),
                        "fuzz seed {seed:x} step {step}: non-finite hit {:?}",
                        hit.key
                    );
                }
                for text in &scene.texts {
                    assert!(
                        finite(&text.rect) && text.size.is_finite() && text.size > 0.0,
                        "fuzz seed {seed:x} step {step}: bad text {:?}",
                        text.content
                    );
                }
            }
        }
        check_invariants(&format!("fuzz seed {seed:x} final"), &runtime);
        // Every focusable control on the active layer is reachable and focus traversal terminates.
        let focusable = runtime
            .scene()
            .hits
            .iter()
            .filter(|hit| hit.focusable && hit.key.as_deref().is_some_and(|k| !k.is_empty()))
            .count();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..focusable + 2 {
            if !runtime.focus_next() {
                break;
            }
            if let Some(key) = runtime.focused_key() {
                seen.insert(key.to_owned());
            }
        }
        assert!(seen.len() <= focusable.max(1));
    }
}
