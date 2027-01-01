//! Trackpad pinch over the viewers, with synthetic gesture steps on the real layout.

use super::*;
use crate::state::PdfZoom;

const ICON: &[u8] = include_bytes!("../../../../../assets/lumen-app-icon-1024.png");

fn scene(name: &str) -> Runtime<State> {
    scene_of(name, (1512.0, 948.0))
}

fn scene_of(name: &str, size: (f32, f32)) -> Runtime<State> {
    let dir = temp_dir(&format!("pinch-{name}"));
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.apply_scene(name);
    state.handle_resize(size.0, size.1);
    let mut runtime = runtime_for(state, size);
    // Past the media cross-fade, so rects are where they stay.
    runtime.frame(1.0);
    runtime
}

fn pinch(runtime: &mut Runtime<State>, at: (f32, f32), delta: f32) {
    lumen_framework::pinch(runtime, at.0, at.1, delta, crate::view::pinch::on_pinch);
    runtime.frame(1.0);
}

/// The whole box of the element keyed `key`, also where its pane cuts it off.
fn rect(runtime: &Runtime<State>, key: &str) -> lumen_framework::Rect {
    runtime
        .scene()
        .hits
        .iter()
        .rev()
        .find(|hit| hit.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"))
        .shape
}

fn centre(runtime: &Runtime<State>, key: &str) -> (f32, f32) {
    rect(runtime, key).center()
}

fn scale(runtime: &mut Runtime<State>) -> f32 {
    runtime.state_mut().image_effective_scale()
}

#[test]
fn pinch_magnifies_the_picture_around_the_pointer() {
    let mut rt = scene("editor-jpeg");
    // A picture large enough to overflow the pane once zoomed.
    if let Some(viewer) = rt.state_mut().raw().viewer.as_mut() {
        viewer.image_png = Some(ICON.to_vec());
    }
    rt.frame(1.0);
    rt.state_mut().image_zoom_actual();
    rt.state_mut().image_zoom_by(2.0);
    rt.frame(1.0);
    let canvas = rect(&rt, "viewer.image.canvas");
    let before = rect(&rt, "viewer.image.bitmap");
    assert!(before.w > canvas.w, "the picture overflows, so it can pan");
    let (cx, cy) = canvas.center();
    let at = (cx + 60.0, cy + 40.0);
    let start = scale(&mut rt);
    pinch(&mut rt, at, -0.2);
    let smaller = scale(&mut rt);
    assert!((smaller - start * 0.8).abs() < 0.01, "{start} -> {smaller}");
    let after = rect(&rt, "viewer.image.bitmap");
    let point = |r: lumen_framework::Rect| ((at.0 - r.x) / r.w, (at.1 - r.y) / r.h);
    let (from, to) = (point(before), point(after));
    assert!(
        (from.0 - to.0).abs() < 0.005 && (from.1 - to.1).abs() < 0.005,
        "the pixel under the pointer stays: {from:?} -> {to:?}"
    );
}

/// A failure stands beside the picture that is still good, and the controls stay.
#[test]
fn a_size_that_could_not_be_drawn_is_named_beside_the_picture() {
    for (name, picture, control) in [
        ("viewer-svg", "viewer.svg.bitmap", "viewer.svg.zoom_out"),
        ("viewer-pdf", "viewer.pdf.page", "viewer.pdf.zoom_out"),
    ] {
        let mut rt = scene(name);
        // The drawing comes from the worker.
        for _ in 0..2 {
            rt.state_mut()
                .settle_for_snapshot(std::time::Duration::from_secs(20));
            rt.frame(1.0);
        }
        assert!(
            !rt.tree_text().contains("viewer.document.failure"),
            "{name}"
        );
        rt.state_mut().fail_shown_document();
        rt.frame(1.0);
        let tree = rt.tree_text();
        for key in ["viewer.document.failure", picture, control] {
            assert!(tree.contains(key), "{name}: no {key}");
        }
        assert!(tree.contains("longer than 15 seconds"), "{name}: no reason");
    }
}

#[test]
fn a_held_document_says_why_and_opens_when_asked() {
    let mut rt = scene("viewer-document-held");
    assert!(
        rt.tree_text().contains("Lumen closed while it was opening"),
        "{}",
        rt.tree_text()
    );
    assert!(
        !rt.tree_text().contains("viewer.pdf.external"),
        "nothing of it is read"
    );
    click(&mut rt, "viewer.document.held_open");
    rt.frame(1.0);
    assert!(!rt.tree_text().contains("viewer.document.held_open"));
    assert!(
        rt.tree_text().contains("viewer.pdf.external"),
        "the viewer is back"
    );
}

#[test]
fn pinch_stays_inside_the_viewers_zoom_limits() {
    let mut rt = scene("viewer-image-apng");
    let at = centre(&rt, "viewer.image.canvas");
    for _ in 0..30 {
        pinch(&mut rt, at, 0.9);
    }
    assert!((scale(&mut rt) - 16.0).abs() < 1e-3);
    for _ in 0..30 {
        pinch(&mut rt, at, -0.9);
    }
    assert!((scale(&mut rt) - 0.05).abs() < 1e-3);
    pinch(&mut rt, at, f32::NAN);
    assert!((scale(&mut rt) - 0.05).abs() < 1e-3);
}

#[test]
fn pinch_beside_the_picture_changes_nothing() {
    let mut rt = scene("viewer-image-apng");
    let start = scale(&mut rt);
    let canvas = rect(&rt, "viewer.image.canvas");
    pinch(&mut rt, (canvas.x - 40.0, canvas.y + 40.0), 0.5);
    assert!((scale(&mut rt) - start).abs() < 1e-6);
}

#[test]
fn pinch_zooms_an_svg_drawing() {
    let mut rt = scene("viewer-svg");
    // The picture is drawn on the viewer worker.
    rt.state_mut()
        .settle_for_snapshot(std::time::Duration::from_secs(20));
    rt.frame(1.0);
    let at = centre(&rt, "viewer.svg.canvas");
    let start = scale(&mut rt);
    pinch(&mut rt, at, 0.25);
    assert!((scale(&mut rt) - start * 1.25).abs() < 0.01);
}

#[test]
fn pinch_steps_the_pdf_zoom_around_the_pointer() {
    // A short window, so the page is taller than the pane and scrolls.
    let mut rt = scene_of("viewer-pdf", (1512.0, 500.0));
    let zoom = |rt: &mut Runtime<State>| rt.state_mut().viewer_pdf().expect("pdf").zoom;
    let at = {
        let canvas = rect(&rt, "viewer.pdf.canvas");
        (canvas.center().0, canvas.y + 120.0)
    };
    // Small steps add up to one rung of the ladder the +/- keys use.
    pinch(&mut rt, at, -0.08);
    pinch(&mut rt, at, -0.08);
    assert_eq!(zoom(&mut rt), PdfZoom::FitWidth);
    let before = rect(&rt, "viewer.pdf.page");
    pinch(&mut rt, at, -0.08);
    let PdfZoom::Percent(smaller) = zoom(&mut rt) else {
        panic!("pinching leaves fit width")
    };
    let after = rect(&rt, "viewer.pdf.page");
    assert!(after.w < before.w, "{smaller}%: {before:?} -> {after:?}");
    // Scrolled down a tall page, the line under the pointer stays where it is.
    rt.state_mut().raw().viewer_scroll.clone_from(&100.0);
    rt.frame(1.0);
    let tall = rect(&rt, "viewer.pdf.page");
    pinch(&mut rt, at, -0.3);
    let short = rect(&rt, "viewer.pdf.page");
    let from = (at.1 - tall.y) / tall.h;
    let to = (at.1 - short.y) / short.h;
    assert!(
        (from - to).abs() < 0.01,
        "height under the pointer: {from} -> {to}"
    );
    pinch(&mut rt, at, 0.3);
    let PdfZoom::Percent(back) = zoom(&mut rt) else {
        panic!("percent zoom")
    };
    assert_eq!(back, smaller, "one rung down and one up");
}

#[test]
fn pinch_zooms_the_chat_lightbox() {
    let mut rt = scene("chat-lightbox");
    let at = centre(&rt, "lightbox.stage");
    let zoom = |rt: &mut Runtime<State>| rt.state_mut().image_lightbox().expect("open").zoom;
    let start = zoom(&mut rt);
    pinch(&mut rt, at, 0.2);
    assert!((zoom(&mut rt) - start * 1.2).abs() < 0.01);
}
