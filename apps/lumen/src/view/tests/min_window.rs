//! Every dialog stays usable at the minimum window size: each control sits inside the window
//! and its dialog, or inside the dialog's scroll viewport, and no two controls overlap.

use super::*;
use lumen_framework::{HitTarget, Rect};

const WINDOW: (f32, f32) = (600.0, 400.0);

/// Scenes that open a dialog. Pages behind them scroll on their own and are not dialogs.
const DIALOG_SCENES: &[&str] = &[
    "new-workspace",
    "new-workspace-filled",
    "ko-new-workspace",
    "workspace-board",
    "cleanup",
    "setup-guide",
    "quick-commands",
    "onboarding",
    "onboarding-ko",
    "onboarding-integrations",
    "edit-details-links",
    "ko-edit-details-links",
    "edit-details",
    "feature-wall",
    "automations-editor",
    "automations-editor-ko",
    "shortcuts-sheet",
];

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x - 1.0
        && inner.y >= outer.y - 1.0
        && inner.x + inner.w <= outer.x + outer.w + 1.0
        && inner.y + inner.h <= outer.y + outer.h + 1.0
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x + a.w - 1.0 > b.x && b.x + b.w - 1.0 > a.x && a.y + a.h - 1.0 > b.y && b.y + b.h - 1.0 > a.y
}

fn ancestors<'a>(hits: &'a [HitTarget], hit: &'a HitTarget) -> impl Iterator<Item = usize> + 'a {
    std::iter::successors(hit.parent.map(|p| p as usize), move |&at| {
        hits.get(at).and_then(|h| h.parent).map(|p| p as usize)
    })
}

/// Controls of the scene's dialogs that cannot be reached at the minimum window size.
fn violations(hits: &[HitTarget]) -> Vec<String> {
    let window = Rect::new(0.0, 0.0, WINDOW.0, WINDOW.1);
    let key = |h: &HitTarget| h.key.as_deref().unwrap_or("?").to_owned();
    let role = |h: &HitTarget, role: &str| h.role.as_deref() == Some(role);
    let mut controls = Vec::new();
    let mut out = Vec::new();
    for (at, hit) in hits.iter().enumerate() {
        if !hit.press {
            continue;
        }
        let Some(dialog) = ancestors(hits, hit)
            .find(|&a| role(&hits[a], "dialog") || role(&hits[a], "alertdialog"))
        else {
            continue;
        };
        // A full page is also announced as a dialog; its own list scrolls under the dialog.
        if key(&hits[dialog]).starts_with("page.surface.") {
            continue;
        }
        let scrolled = ancestors(hits, hit).any(|a| key(&hits[a]).ends_with("dialog_scroll"));
        if !scrolled && !(inside(hit.shape, window) && inside(hit.shape, hits[dialog].shape)) {
            out.push(format!("{} off-screen {:?}", key(hit), hit.shape));
        }
        controls.push(at);
    }
    for (index, &a) in controls.iter().enumerate() {
        for &b in &controls[index + 1..] {
            let (first, second) = (&hits[a], &hits[b]);
            if first.layer == second.layer
                && !ancestors(hits, second).any(|x| x == a)
                && !ancestors(hits, first).any(|x| x == b)
                && overlap(first.rect, second.rect)
            {
                out.push(format!("{} overlaps {}", key(first), key(second)));
            }
        }
    }
    out
}

#[test]
fn dialog_controls_stay_reachable_at_the_minimum_window_size() {
    let root = lumen_core::testutil::short_temp_dir();
    let ws = root.join("ws");
    std::fs::create_dir_all(ws.join("src")).expect("create workspace");
    std::fs::write(ws.join("src/main.rs"), "fn main() {}\n").expect("write file");
    let spec = crate::app_spec();
    let mut failures = Vec::new();
    for name in DIALOG_SCENES {
        let data = root.join("data");
        let _ = std::fs::remove_dir_all(&data);
        crate::state::i18n::set_current(crate::state::i18n::Language::En);
        let state = State::desktop_in(data, Some(ws.clone()), true);
        let runtime = lumen_framework::render_scene(&spec, state, Some(name), WINDOW, 1.0)
            .unwrap_or_else(|err| panic!("scene {name}: {err}"));
        for violation in violations(&runtime.scene().hits) {
            failures.push(format!("{name}: {violation}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
