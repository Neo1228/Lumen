//! Chat surface polish: markdown links, the slash popover and the todo panel's lane.

use super::*;
use crate::state::Lang;
use crate::view::chat::inline::explode_links;

fn laid_out(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut runtime = Runtime::new(state, view, size, Env::default());
    runtime.frame(0.0);
    runtime
}

#[test]
fn a_link_label_wraps_into_complete_links() {
    assert_eq!(
        &*explode_links("see [the retry notes](https://docs.invalid/r) now"),
        "see [the](https://docs.invalid/r) [retry](https://docs.invalid/r) [notes](https://docs.invalid/r) now"
    );
    assert_eq!(&*explode_links("plain text"), "plain text");
    assert_eq!(&*explode_links("[one](a.rs)"), "[one](a.rs)");
    assert_eq!(&*explode_links("[a [b](c)"), "[a [b](c)");
}

#[test]
fn every_wrapped_line_of_a_link_keeps_its_target() {
    let text =
        "Read [the long retry policy notes for the stream client](https://docs.invalid/r) first.";
    let lines = wrap_inline_to_width(text, 13.0, 120.0, 140.0);
    assert!(lines.len() > 2, "{lines:?}");
    let mut labelled: Vec<String> = Vec::new();
    for line in &lines {
        for span in inline_spans(line) {
            match span.link.as_deref() {
                Some(target) => {
                    assert_eq!(target, "https://docs.invalid/r");
                    labelled.push(span.text.trim().to_owned());
                }
                None => assert!(!span.text.contains("]("), "raw link syntax on {line:?}"),
            }
        }
    }
    assert_eq!(
        labelled.join(" ").split_whitespace().collect::<Vec<_>>(),
        [
            "the", "long", "retry", "policy", "notes", "for", "the", "stream", "client"
        ]
    );
}

#[test]
fn a_link_is_painted_as_a_pressable_run_with_its_label_only() {
    let dir = temp_dir("link-scene");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let build = crate::state::scenes()
        .iter()
        .find(|(name, _)| *name == "chat-rich")
        .map(|(_, build)| *build)
        .expect("chat-rich scene");
    build(&mut state);
    let runtime = laid_out(state, (1568.0, 1005.0));
    let tree = runtime.tree_text();
    assert!(tree.contains("role=link"), "no link run in the tree");
    assert!(!tree.contains("](https"), "raw link syntax painted");
}

#[test]
fn slash_rows_are_pressable_and_accepting_one_fills_the_draft() {
    let dir = temp_dir("slash-click");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_resize(1568.0, 1005.0);
    state.handle_key(lumen_framework::KeyInput::Text("/ne".into()));
    let mut runtime = laid_out(state, (1568.0, 1005.0));
    assert!(runtime.tree_text().contains("key=slash.row.0 "));
    runtime.state_mut().slash_popup_accept(0);
    assert_eq!(runtime.state().composer().draft, "/new ");
}

fn scene_tree(name: &str, scene: &str) -> String {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene(scene), "unknown scene {scene}");
    tree(state, 1512.0, 982.0)
}

#[test]
fn the_agent_action_row_carries_scroll_to_top_and_the_message_time() {
    let text = scene_tree("action-row-time", "chat-md");
    assert!(
        text.contains(".top role=button label=\"Scroll this message to top\""),
        "{text}"
    );
    // The scene pins its clock to 15:42 UTC and stamps the reply ten minutes earlier.
    assert!(text.contains("Text \"3:32 PM\""), "{text}");
}

#[test]
fn the_rollup_lists_the_turns_files_and_unfolds_a_real_diff() {
    let closed = scene_tree("rollup-closed", "chat-md");
    assert!(closed.contains("Text \"3 changed files\""), "{closed}");
    assert!(closed.contains("label=\"Review\"") && closed.contains("label=\"Restore files\""));
    assert!(closed.contains("label=\"Show diff: src/backoff.rs\" checked=false"));
    assert!(!closed.contains("CAP_MS"), "folded files draw no diff");
    let open = scene_tree("rollup-open", "chat-rollup");
    assert!(
        open.contains("label=\"Show diff: src/backoff.rs\" checked=true"),
        "{open}"
    );
    assert!(open.contains("Text \"Edited\""), "{open}");
    assert!(
        open.contains("CAP_MS"),
        "the snapshot diff text is drawn: {open}"
    );
}

#[test]
fn lists_and_chips_stay_on_the_pixel_grid() {
    // An inline code chip after prose of a fractional width gets a gap that lands it on a
    // whole pixel.
    let text = scene_tree("chip-grid", "chat-md");
    let chip = text
        .lines()
        .find(|line| line.contains("Text \"watchdog\""))
        .expect("the list item with a code chip");
    let x = chip
        .split('[')
        .nth(1)
        .and_then(|rest| rest.split(',').next());
    assert!(x.is_some_and(|x| x.parse::<f32>().is_ok()), "{chip}");
}

/// `[x,y WxH]` rectangle at the end of a tree line.
fn tree_rect(line: &str) -> Option<(f32, f32, f32, f32)> {
    let inner = line.rsplit_once('[')?.1.strip_suffix(']')?;
    let (at, size) = inner.split_once(' ')?;
    let (x, y) = at.split_once(',')?;
    let (w, h) = size.split_once('x')?;
    Some((
        x.parse().ok()?,
        y.parse().ok()?,
        w.parse().ok()?,
        h.parse().ok()?,
    ))
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Popup and row geometry of one rendered frame: the panel sits inside the window, every row sits
/// inside the panel and every run of a row (text, glyph, spacer) sits inside its row, so nothing
/// is drawn past a boundary that would clip it. Returns the number of rows seen.
fn assert_popup_rows_contained(
    tree: &str,
    popup_key: &str,
    row_prefix: &str,
    window: (f32, f32),
) -> usize {
    let mut popup = None;
    let mut row: Option<(usize, (f32, f32, f32, f32))> = None;
    let mut rows = 0;
    for line in tree.lines() {
        let Some(rect) = tree_rect(line) else {
            continue;
        };
        let (x, y, w, h) = rect;
        if line.contains(&format!("key={popup_key} ")) {
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= window.0 + 0.5 && y + h <= window.1 + 0.5,
                "{popup_key} outside the window {window:?}: {line}"
            );
            popup = Some(rect);
            row = None;
            continue;
        }
        let Some(panel) = popup else {
            continue;
        };
        if line.contains(&format!("key={row_prefix}")) {
            assert!(
                x >= panel.0 - 0.5
                    && x + w <= panel.0 + panel.2 + 0.5
                    && y >= panel.1 - 0.5
                    && y + h <= panel.1 + panel.3 + 0.5,
                "row outside its panel {panel:?}: {line}"
            );
            row = Some((indent_of(line), rect));
            rows += 1;
            continue;
        }
        if let Some((indent, bounds)) = row {
            if indent_of(line) <= indent {
                row = None;
                continue;
            }
            assert!(
                x >= bounds.0 - 0.5
                    && x + w <= bounds.0 + bounds.2 + 0.5
                    && y >= bounds.1 - 0.5
                    && y + h <= bounds.1 + bounds.3 + 0.5,
                "run outside its row {bounds:?}: {line}"
            );
        }
    }
    rows
}

#[test]
fn popup_rows_stay_inside_their_row_and_panel_at_every_width_and_language() {
    let scenes = [
        ("slash-popup", "slash.popup", "slash.row."),
        ("slash-popup-long", "slash.popup", "slash.row."),
        ("slash-popup-mcp", "slash.popup", "slash.row."),
        ("slash-popup-ko", "slash.popup", "slash.row."),
        ("slash-popup-few", "slash.popup", "slash.row."),
        ("mention-popup-long", "mention.popup", "mention.row."),
        ("mention-popup-ko", "mention.popup", "mention.row."),
    ];
    for (scene, popup, prefix) in scenes {
        for lang in [Lang::En, Lang::Ko] {
            for light in [false, true] {
                // The narrowest supported window, wider ones, and a short one that pins the popup to the top.
                for (width, height) in [
                    (700.0, 900.0),
                    (1000.0, 900.0),
                    (1512.0, 948.0),
                    (900.0, 360.0),
                ] {
                    let dir = temp_dir(&format!("popup-fit-{scene}"));
                    let mut state = State::new_with_data_dir(dir.join("data"));
                    assert!(state.apply_scene(scene), "unknown scene {scene}");
                    state.handle_resize(width, height);
                    state.set_language(lang);
                    if light {
                        state.set_theme(false);
                    }
                    let text = tree(state, width, height);
                    let rows = assert_popup_rows_contained(&text, popup, prefix, (width, height));
                    assert!(
                        rows > 0,
                        "{scene} {lang:?} {width}x{height}: no rows\n{text}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_slash_row_without_a_description_is_one_line_and_with_one_is_two() {
    let heights = |scene: &str| -> Vec<(String, f32)> {
        let dir = temp_dir(&format!("slash-heights-{scene}"));
        let mut state = State::new_with_data_dir(dir.join("data"));
        assert!(state.apply_scene(scene));
        state.handle_resize(1000.0, 900.0);
        tree(state, 1000.0, 900.0)
            .lines()
            .filter(|line| line.contains("key=slash.row."))
            .filter_map(|line| {
                let label = line.split("label=\"").nth(1)?.split('"').next()?.to_owned();
                Some((label, tree_rect(line)?.3))
            })
            .collect()
    };
    let rows = heights("slash-popup-long");
    assert!(rows.len() >= 4, "{rows:?}");
    for (label, height) in rows {
        let described = label.contains(" — ");
        assert_eq!(height, if described { 46.0 } else { 30.0 }, "{label}");
    }
}
