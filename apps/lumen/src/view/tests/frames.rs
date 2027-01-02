//! The frame sweep: every dialog and page of every scene keeps the rules of
//! `docs/design/frames.md`. A dialog built by hand fails here.

use super::*;
use crate::view::widgets::controls::DIALOG_GAP;
use crate::view::widgets::frame::{CLOSE_RIGHT, CLOSE_SIZE, CLOSE_TOP, DialogWidth, POPOVER_W};
use lumen_framework::HitTarget;

/// Dialog-role surfaces that take no dialog frame, with the reason in
/// `docs/design/frames.md`. A trailing `.` matches a family.
const EXCEPTIONS: &[&str] = &[
    "page.surface.",
    "lightbox.stage",
    "floating.panel",
    "picker.panel",
    "quick.panel",
    "usage.panel",
    "browser.overlay.panel",
    "browser.prompt.card",
    "worker.sheet.panel",
    "symbol.picker",
    "sheet.dialog",
    "onboarding.dialog",
];

/// Popovers anchored to a control: one width, a compact title.
const POPOVERS: &[&str] = &[
    "accounts.panel",
    "ports.panel",
    "ssh.panel",
    "resources.panel",
    "attention.panel",
];

fn matches_any(key: &str, list: &[&str]) -> bool {
    list.iter()
        .any(|entry| key == *entry || (entry.ends_with('.') && key.starts_with(entry)))
}

fn role_of(hit: &HitTarget) -> &str {
    hit.role.as_deref().unwrap_or_default()
}

fn key_of(hit: &HitTarget) -> &str {
    hit.key.as_deref().unwrap_or_default()
}

/// Whether `hit` sits under the element at `root`.
fn under(hits: &[HitTarget], hit: &HitTarget, root: usize) -> bool {
    let mut at = hit.parent;
    while let Some(index) = at {
        if index as usize == root {
            return true;
        }
        at = hits.get(index as usize).and_then(|parent| parent.parent);
    }
    false
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.5
}

/// What the dialog at `root` breaks.
fn dialog_violations(hits: &[HitTarget], root: usize, focused: Option<&str>) -> Vec<String> {
    let panel = &hits[root];
    let key = key_of(panel);
    let mut out = Vec::new();
    let popover = matches_any(key, POPOVERS);
    let width = panel.shape.w;
    let widths = [
        DialogWidth::Confirm,
        DialogWidth::Form,
        DialogWidth::Detail,
        DialogWidth::Workbench,
    ];
    if popover {
        if !near(width, POPOVER_W) {
            out.push(format!("popover width {width}"));
        }
    } else if !widths.iter().any(|w| near(width, w.px())) {
        out.push(format!("width {width} is not in the set"));
    }
    let inside: Vec<&HitTarget> = hits.iter().filter(|h| under(hits, h, root)).collect();
    if !popover {
        match inside.iter().find(|h| key_of(h) == "frame.title") {
            Some(title) => {
                // A trail (the way back to the previous step) may stand above the title.
                let trail = inside
                    .iter()
                    .find(|h| key_of(h) == "frame.trail")
                    .map_or(0.0, |h| h.shape.h + DIALOG_GAP);
                let x = title.shape.x - panel.shape.x;
                let y = title.shape.y - panel.shape.y - trail;
                // 24 inside the panel, and 1 more for a panel that paints its border inside.
                if !(near(x, 24.0) || near(x, 25.0)) || !(near(y, 24.0) || near(y, 25.0)) {
                    out.push(format!("title at {x},{y}"));
                }
            }
            None => out.push("no frame.title".to_owned()),
        }
    }
    for hit in &inside {
        let is_close = hit.press
            && near(hit.shape.w, CLOSE_SIZE)
            && near(hit.shape.h, CLOSE_SIZE)
            && (key_of(hit).contains("close") || key_of(hit).ends_with(".x"));
        if is_close && !popover {
            let right = panel.shape.x + panel.shape.w - (hit.shape.x + hit.shape.w);
            let top = hit.shape.y - panel.shape.y;
            if !near(right, CLOSE_RIGHT) || !near(top, CLOSE_TOP) {
                out.push(format!("close {} at right {right} top {top}", key_of(hit)));
            }
        }
    }
    // Buttons in the bottom band belong to the footer row.
    let floor = panel.shape.y + panel.shape.h - 60.0;
    for hit in &inside {
        if hit.press
            && role_of(hit) == "button"
            && hit.shape.y > floor
            && !popover
            && !key_of(hit).contains(".row.")
        {
            let footer = hits
                .iter()
                .enumerate()
                .any(|(index, h)| key_of(h) == "frame.footer" && under(hits, hit, index));
            if !footer {
                out.push(format!("{} is outside frame.footer", key_of(hit)));
            }
        }
    }
    out.extend(order_violations(hits, root));
    let field = |h: &&HitTarget| matches!(role_of(h), "textbox" | "searchbox" | "combobox");
    if let Some(focused) = focused
        && !popover
        && inside.iter().any(|h| h.focusable && field(h))
        && !inside.iter().any(|h| key_of(h) == focused && field(h))
    {
        out.push(format!("focus skips the first field for {focused}"));
    }
    match focused {
        _ if popover => {}
        None => out.push("no focus start".to_owned()),
        Some(focused) => {
            let destroys = ["delete", "remove", "discard", "forget"]
                .iter()
                .any(|word| focused.rsplit('.').next().unwrap_or(focused).contains(word));
            if destroys || !inside.iter().any(|h| key_of(h) == focused) {
                out.push(format!("focus starts on {focused}"));
            }
        }
    }
    out
}

/// In a footer the way out stands before the main action; another choice may stand first.
fn order_violations(hits: &[HitTarget], root: usize) -> Vec<String> {
    const OUT: &[&str] = &["cancel", "close", "back", "dismiss", "no"];
    const ACT: &[&str] = &[
        "accept", "allow", "confirm", "create", "go", "insert", "run", "save", "send", "submit",
        "yes",
    ];
    let verb = |hit: &HitTarget| {
        key_of(hit)
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let mut footer: Vec<&HitTarget> = hits
        .iter()
        .filter(|h| h.press && role_of(h) == "button" && under(hits, h, root))
        .filter(|h| {
            hits.iter()
                .enumerate()
                .any(|(i, f)| key_of(f) == "frame.footer" && under(hits, h, i))
        })
        .collect();
    footer.sort_by(|a, b| a.shape.x.total_cmp(&b.shape.x));
    let main_act = footer.iter().rposition(|h| ACT.contains(&verb(h).as_str()));
    let last_out = footer.iter().rposition(|h| OUT.contains(&verb(h).as_str()));
    match (main_act, last_out) {
        (Some(act), Some(out)) if act < out => {
            vec![format!(
                "footer order: {} stands before {}",
                key_of(footer[act]),
                key_of(footer[out])
            )]
        }
        _ => Vec::new(),
    }
}

/// The header of a full page keeps the title and the close button where all pages do.
fn page_violations(hits: &[HitTarget], root: usize) -> Vec<String> {
    let panel = &hits[root];
    let mut out = Vec::new();
    let inside: Vec<&HitTarget> = hits.iter().filter(|h| under(hits, h, root)).collect();
    if !inside.iter().any(|h| key_of(h) == "frame.page_title") {
        out.push("no frame.page_title".to_owned());
    }
    match inside.iter().find(|h| key_of(h).starts_with("page.close.")) {
        Some(close) => {
            let right = panel.shape.x + panel.shape.w - (close.shape.x + close.shape.w);
            if !near(right, CLOSE_RIGHT) {
                out.push(format!("page close at right {right}"));
            }
        }
        None => out.push("page has no close".to_owned()),
    }
    out
}

fn top_dialog(runtime: &Runtime<State>) -> Option<usize> {
    let hits = &runtime.scene().hits;
    (0..hits.len())
        .filter(|&i| matches!(role_of(&hits[i]), "dialog" | "alertdialog"))
        .max_by_key(|&i| hits[i].layer)
}

/// Escape closes the dialog; a dialog with a filter may clear it first.
fn closes_on_escape(runtime: &mut Runtime<State>, key: &str) -> bool {
    for _ in 0..2 {
        runtime
            .state_mut()
            .handle_key(lumen_framework::KeyInput::Escape);
        runtime.frame(0.0);
        if !runtime.scene().hits.iter().any(|h| key_of(h) == key) {
            return true;
        }
    }
    false
}

/// Run the sweep over `names`; returns the dialogs and pages seen.
pub(super) fn frames_sweep(names: &[&str]) -> usize {
    let mut failures = Vec::new();
    let mut seen = 0;
    for name in names {
        let dir = temp_dir("frames");
        let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
        if matches!(*name, "skills" | "artifacts" | "quick" | "jump") {
            state.set_workspace(&dir);
        }
        assert!(state.apply_scene(name), "unknown scene {name}");
        state.handle_resize(1512.0, 948.0);
        let mut runtime = runtime_for(state, (1512.0, 948.0));
        let Some(root) = top_dialog(&runtime) else {
            continue;
        };
        seen += 1;
        let hits = &runtime.scene().hits;
        let key = key_of(&hits[root]).to_owned();
        let page = key.starts_with("page.surface.");
        let mut found = if page {
            page_violations(hits, root)
        } else if matches_any(&key, EXCEPTIONS) {
            Vec::new()
        } else {
            dialog_violations(hits, root, runtime.focused_key())
        };
        // First run and the crash report ask for an answer before they go.
        let stays = matches!(key.as_str(), "onboarding.dialog" | "browser.prompt.card");
        if !page && !stays && !closes_on_escape(&mut runtime, &key) {
            found.push("Escape does not close it".to_owned());
        }
        failures.extend(found.iter().map(|f| format!("{name} [{key}]: {f}")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    seen
}

/// The sweep must be able to fail: a hand-built dialog of an odd width is caught.
#[test]
fn a_hand_built_dialog_is_caught() {
    let hit = |key: &str, role: &str, rect: lumen_framework::Rect| {
        let mut hit = HitTarget::new(rect).with_key(key);
        hit.role = Some(role.into());
        hit
    };
    let panel = hit(
        "mine.dialog",
        "dialog",
        lumen_framework::Rect::new(0.0, 0.0, 473.0, 300.0),
    );
    let found = dialog_violations(&[panel], 0, None);
    assert!(found.iter().any(|f| f.contains("width 473")), "{found:?}");
    assert!(found.iter().any(|f| f == "no frame.title"), "{found:?}");
}

/// Closing a dialog puts focus back on what opened it.
#[test]
fn focus_returns_to_the_opener() {
    let dir = temp_dir("frames-return");
    let state = State::new_with_data_dir(dir.join("data"));
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    runtime.focus_next();
    let opener = runtime.focused_key().map(str::to_owned);
    assert!(opener.is_some());
    runtime.state_mut().open_about_dialog();
    runtime.frame(0.0);
    assert_eq!(runtime.focused_key(), Some("about.check"));
    assert!(closes_on_escape(&mut runtime, "about.dialog"));
    assert_eq!(runtime.focused_key().map(str::to_owned), opener);
}
