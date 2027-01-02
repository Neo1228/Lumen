//! The frame sweep: every modal surface of every scene keeps the rules of
//! `docs/design/frames.md`. A dialog built by hand fails here.

use super::*;
use crate::view::widgets::controls::DIALOG_GAP;
use crate::view::widgets::frame::{
    CLOSE_RIGHT, CLOSE_SIZE, CLOSE_TOP, DialogWidth, FOOTER_INSET, POPOVER_W,
};
use lumen_framework::{AppSpec, HitTarget, KeyInput, press_named_key};
use std::collections::BTreeSet;

/// Dialogs that keep the dialog frame.
const FRAMED: &[&str] = &[
    "about.dialog",
    "addrepo.panel",
    "agent_command.dialog",
    "agent_hooks.dialog",
    "agents.changed",
    "agents.dialog",
    "automation.delete.dialog",
    "automations.editor",
    "board.panel",
    "bots.import.dialog",
    "bots.new.dialog",
    "bots.share.dialog",
    "bots.templates.dialog",
    "browser.clear.dialog",
    "cleanup.panel",
    "confirm.dialog",
    "consent.dialog",
    "crash.dialog",
    "details.dialog",
    "export.dialog",
    "link.ask",
    "newws.panel",
    "notify.dialog",
    "paste.dialog",
    "ports.dialog",
    "quick.delete",
    "quick.edit",
    "quick.panel",
    "remote.askpass",
    "remote.dialog",
    "remote.panel",
    "scm.confirm.dialog",
    "scm.secrets.dialog",
    "settings.browser.dialog",
    "settings.mcp.catalog.dialog",
    "setup.panel",
    "skills.install.dialog",
    "skills.share.dialog",
    "ssh.add",
    "task.panel",
    "telemetry.dialog",
    "trust.dialog",
    "update.dialog",
    "whatsnew.dialog",
];

/// Popovers anchored to a control: one width, a compact title.
const POPOVERS: &[&str] = &[
    "accounts.panel",
    "ports.panel",
    "resources.panel",
    "usage.panel",
];

/// Modal surfaces that take no dialog frame, with the reason in `docs/design/frames.md`.
const EXCEPTIONS: &[&str] = &[
    "lightbox.stage",
    "onboarding.dialog",
    "picker.panel",
    "sheet.dialog",
    "worker.sheet.panel",
];

/// Dialogs that wait for an answer: Escape does not dismiss them.
const STAYS: &[&str] = &["onboarding.dialog"];

/// Buttons that carry out what a dialog asks.
const ACTS: &[&str] = &[
    "accept", "allow", "confirm", "create", "download", "go", "insert", "install", "lumen", "run",
    "save", "send", "submit", "test", "yes",
];

/// Confirmations the rules are about: a destructive answer never has the focus.
const DESTRUCTIVE: &[&str] = &["delete", "remove", "discard", "forget"];

const WAY_OUT: &[&str] = &["back", "cancel", "close", "close_x", "dismiss", "no", "x"];

fn role_of(hit: &HitTarget) -> &str {
    hit.role.as_deref().unwrap_or_default()
}

fn key_of(hit: &HitTarget) -> &str {
    hit.key.as_deref().unwrap_or_default()
}

fn verb(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or_default()
}

fn modal(hit: &HitTarget) -> bool {
    hit.access.as_ref().is_some_and(|access| access.modal)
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
    (a - b).abs() <= 0.5
}

fn inside(hits: &[HitTarget], root: usize) -> Vec<&HitTarget> {
    hits.iter().filter(|h| under(hits, h, root)).collect()
}

/// Buttons of the footer row, left to right.
fn footer(hits: &[HitTarget], root: usize) -> Vec<&HitTarget> {
    let mut out: Vec<&HitTarget> = hits
        .iter()
        .filter(|h| role_of(h) == "button" && under(hits, h, root))
        .filter(|h| {
            hits.iter()
                .enumerate()
                .any(|(i, f)| key_of(f) == "frame.footer" && under(hits, h, i))
        })
        .collect();
    out.sort_by(|a, b| a.shape.x.total_cmp(&b.shape.x));
    out
}

/// What the layout of the dialog at `root` breaks.
fn layout_violations(hits: &[HitTarget], root: usize) -> Vec<String> {
    let panel = &hits[root];
    let mut out = Vec::new();
    let popover = POPOVERS.contains(&key_of(panel));
    let width = panel.shape.w;
    let widths = [
        DialogWidth::Confirm,
        DialogWidth::Form,
        DialogWidth::Detail,
        DialogWidth::Workbench,
    ];
    let inside = inside(hits, root);
    if popover {
        if !near(width, POPOVER_W) && key_of(panel) != "usage.panel" {
            out.push(format!("popover width {width}"));
        }
        return out;
    }
    if !widths.iter().any(|w| near(width, w.px())) {
        out.push(format!("width {width} is not in the set"));
    }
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
    for hit in &inside {
        let is_close = hit.press
            && near(hit.shape.w, CLOSE_SIZE)
            && near(hit.shape.h, CLOSE_SIZE)
            && (key_of(hit).contains("close") || key_of(hit).ends_with(".x"));
        if is_close {
            let right = panel.shape.x + panel.shape.w - (hit.shape.x + hit.shape.w);
            let top = hit.shape.y - panel.shape.y;
            if !near(right, CLOSE_RIGHT) || !near(top, CLOSE_TOP) {
                out.push(format!("close {} at right {right} top {top}", key_of(hit)));
            }
        }
    }
    // Buttons in the bottom band belong to the footer row, or to a composer.
    let floor = panel.shape.y + panel.shape.h - 60.0;
    for hit in &inside {
        let composer = hits
            .iter()
            .enumerate()
            .any(|(i, f)| key_of(f) == "board.composer" && under(hits, hit, i));
        if hit.press
            && role_of(hit) == "button"
            && hit.shape.y > floor
            && !composer
            && !key_of(hit).contains(".row.")
            && !hits
                .iter()
                .enumerate()
                .any(|(i, f)| key_of(f) == "frame.footer" && under(hits, hit, i))
        {
            out.push(format!("{} is outside frame.footer", key_of(hit)));
        }
    }
    let row = footer(hits, root);
    // The way out stands before the main action; another choice may stand first.
    let act = row.iter().rposition(|h| ACTS.contains(&verb(key_of(h))));
    let way = row.iter().rposition(|h| WAY_OUT.contains(&verb(key_of(h))));
    // The update dialog keeps Close last, as it was: Download and Install must not take
    // the place of the way out.
    if let (Some(act), Some(way)) = (act, way)
        && act < way
        && key_of(panel) != "update.dialog"
    {
        out.push(format!(
            "footer order: {} stands before {}",
            key_of(row[act]),
            key_of(row[way])
        ));
    }
    if let Some(last) = row.last() {
        let right = panel.shape.x + panel.shape.w - (last.shape.x + last.shape.w);
        if !near(right, FOOTER_INSET) {
            out.push(format!("footer inset {right} at {}", key_of(last)));
        }
    }
    out
}

/// Focus opens on a text field, a control marked as the safe start or a way out.
fn focus_violations(hits: &[HitTarget], root: usize, focused: Option<&str>) -> Vec<String> {
    let Some(focused) = focused else {
        return vec!["no focus start".to_owned()];
    };
    let inside = inside(hits, root);
    let Some(hit) = inside.iter().find(|h| key_of(h) == focused) else {
        return vec![format!("focus starts outside, on {focused}")];
    };
    let field = |h: &HitTarget| matches!(role_of(h), "textbox" | "searchbox" | "combobox" | "text");
    let marked = hit.access.as_ref().is_some_and(|a| a.initial_focus);
    let mut out = Vec::new();
    if DESTRUCTIVE.iter().any(|word| verb(focused).contains(word)) {
        out.push(format!("focus starts on a destructive {focused}"));
    }
    if !(field(hit) || marked || WAY_OUT.contains(&verb(focused))) {
        out.push(format!("focus starts on the action {focused}"));
    }
    if !field(hit) && inside.iter().any(|h| h.focusable && field(h)) {
        out.push(format!("focus skips the first field for {focused}"));
    }
    out
}

/// The header of a full page keeps the title and the close button where all pages do.
fn page_violations(hits: &[HitTarget], root: usize) -> Vec<String> {
    let panel = &hits[root];
    let mut out = Vec::new();
    let inside = inside(hits, root);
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

/// The topmost modal surface that is a dialog or a full page; menus are not.
fn top_dialog<S: 'static>(runtime: &Runtime<S>) -> Option<usize> {
    let hits = &runtime.scene().hits;
    (0..hits.len())
        .filter(|&i| modal(&hits[i]) && role_of(&hits[i]) != "menu")
        .max_by_key(|&i| hits[i].layer)
}

fn open<S: 'static>(runtime: &Runtime<S>, key: &str) -> bool {
    runtime.scene().hits.iter().any(|h| key_of(h) == key)
}

/// Escape closes the dialog; a dialog with a filter may clear it first.
fn escape_violations<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    key: &str,
) -> Vec<String> {
    for _ in 0..2 {
        press_named_key(spec, runtime, KeyInput::Escape);
        if !open(runtime, key) {
            return Vec::new();
        }
    }
    vec!["Escape does not close it".to_owned()]
}

/// Tab stays inside the dialog.
fn trap_violations<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    key: &str,
) -> Vec<String> {
    for _ in 0..40 {
        press_named_key(spec, runtime, KeyInput::Tab);
        let Some(root) = top_dialog(runtime) else {
            return vec![format!("Tab closed {key}")];
        };
        let hits = &runtime.scene().hits;
        if let Some(focused) = runtime.focused_key()
            && !inside(hits, root).iter().any(|h| key_of(h) == focused)
        {
            return vec![format!("Tab leaves the dialog for {focused}")];
        }
    }
    Vec::new()
}

/// Enter on a way out leaves, and does what pressing the button does: no key handler behind
/// the dialog runs something else. `twin` is the same dialog, pressed instead.
fn enter_violations<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    twin: &mut Runtime<S>,
    key: &str,
) -> Vec<String> {
    let Some(focused) = runtime.focused_key().map(str::to_owned) else {
        return Vec::new();
    };
    // Cancel in the update dialog stops a download and leaves the dialog up.
    if !WAY_OUT.contains(&verb(&focused)) || focused == "update.cancel" || verb(&focused) == "back"
    {
        return Vec::new();
    }
    press_named_key(spec, runtime, KeyInput::Enter);
    press_focused(spec, twin);
    if open(runtime, key) {
        vec![format!("Enter on {focused} does not leave")]
    } else if shape(runtime) == shape(twin) {
        Vec::new()
    } else {
        vec![format!("Enter on {focused} does not only press it")]
    }
}

/// What a click on the focused button does, with the app told of focus as the window tells it.
fn press_focused<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    let tell = |runtime: &mut Runtime<S>| {
        let current = runtime.focused_key().map(str::to_owned);
        if let Some(on_focus_change) = spec.on_focus_change {
            on_focus_change(runtime.state_mut(), current.as_deref());
        }
        runtime.frame(0.0);
    };
    tell(runtime);
    runtime.activate_focused();
    runtime.frame(0.0);
    tell(runtime);
}

/// The keys on screen, in order.
fn shape<S: 'static>(runtime: &Runtime<S>) -> Vec<String> {
    let hits = &runtime.scene().hits;
    // Session ids carry the time they were made.
    hits.iter()
        .map(|h| {
            let mut key = String::new();
            for part in key_of(h).split_inclusive(['.', '-', ':']) {
                let word = part.trim_end_matches(['.', '-', ':']);
                if word.len() < 6 || !word.chars().all(|c| c.is_ascii_hexdigit()) {
                    key.push_str(part);
                }
            }
            key
        })
        .collect()
}

/// Closing puts focus back on what had it before the dialog opened.
fn return_violations<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    key: &str,
    open_it: impl FnOnce(&mut S),
) -> Vec<String> {
    press_named_key(spec, runtime, KeyInput::Tab);
    let opener = runtime.focused_key().map(str::to_owned);
    open_it(runtime.state_mut());
    runtime.frame(0.0);
    let mut out = escape_violations(spec, runtime, key);
    // A page under the dialog keeps its own focus; the opener is only reachable without one.
    let back_home = top_dialog(runtime).is_none();
    let opener_there = opener.as_deref().is_some_and(|k| open(runtime, k));
    if out.is_empty() && back_home && opener_there {
        let now = runtime.focused_key().map(str::to_owned);
        if now != opener {
            out.push(format!("focus returns to {now:?}, not {opener:?}"));
        }
    }
    out
}

fn scene_state(name: &str, dir: &std::path::Path) -> State {
    let mut state = State::unsaved(|| State::new_with_data_dir(dir.join("data")));
    if matches!(name, "artifacts" | "quick" | "jump") || name.starts_with("skills") {
        state.set_workspace(dir);
    }
    state.handle_resize(1512.0, 948.0);
    state
}

fn scene_runtime(name: &str, dir: &std::path::Path) -> Runtime<State> {
    let mut state = scene_state(name, dir);
    assert!(state.apply_scene(name), "unknown scene {name}");
    runtime_for(state, (1512.0, 948.0))
}

/// Run the sweep over `names`; returns the surfaces seen.
pub(super) fn frames_sweep(names: &[&str]) -> BTreeSet<String> {
    let spec = crate::app_spec();
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for name in names {
        let dir = temp_dir("frames");
        let runtime = scene_runtime(name, &dir);
        let Some(root) = top_dialog(&runtime) else {
            continue;
        };
        let hits = &runtime.scene().hits;
        let key = key_of(&hits[root]).to_owned();
        let page = key.starts_with("page.surface.") || key == "settings.surface";
        seen.insert(if page { "page".to_owned() } else { key.clone() });
        if page {
            if key != "settings.surface" {
                failures.extend(
                    page_violations(hits, root)
                        .iter()
                        .map(|f| format!("{name} [{key}]: {f}")),
                );
            }
            continue;
        }
        if EXCEPTIONS.contains(&key.as_str()) {
            continue;
        }
        let popover = POPOVERS.contains(&key.as_str());
        let focused = runtime.focused_key().map(str::to_owned);
        let mut found = layout_violations(hits, root);
        if !popover {
            found.extend(focus_violations(hits, root, focused.as_deref()));
        }
        if !STAYS.contains(&key.as_str()) {
            // Each key check starts from the dialog as it opens, on data of its own: a scene
            // that types a saved command would run it the second time.
            let dirs: [_; 5] = std::array::from_fn(|_| temp_dir("frames"));
            let mut fresh = scene_runtime(name, &dirs[0]);
            found.extend(escape_violations(&spec, &mut fresh, &key));
            let mut fresh = scene_runtime(name, &dirs[1]);
            found.extend(trap_violations(&spec, &mut fresh, &key));
            let mut fresh = scene_runtime(name, &dirs[2]);
            if !popover {
                let mut twin = scene_runtime(name, &dirs[4]);
                found.extend(enter_violations(&spec, &mut fresh, &mut twin, &key));
            }
            let mut home = runtime_for(scene_state(name, &dirs[3]), (1512.0, 948.0));
            found.extend(return_violations(&spec, &mut home, &key, |state| {
                state.apply_scene(name);
            }));
        }
        failures.extend(found.iter().map(|f| format!("{name} [{key}]: {f}")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    seen
}

/// Places in the view code that raise a modal surface, per file. A new one fails here until
/// its panel is listed above and a scene opens it.
fn overlay_sites(dir: &std::path::Path, out: &mut usize) {
    const BUILDERS: &[&str] = &[
        "modal_overlay(",
        "modal_frame(",
        "dialog_frame(",
        "menu_frame(",
        "frame(",
        "DialogScaffold::new(",
    ];
    for entry in std::fs::read_dir(dir).expect("view folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            if !path.ends_with("tests") {
                overlay_sites(&path, out);
            }
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("source");
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        for builder in BUILDERS {
            for (at, _) in source.match_indices(builder) {
                let before = &source[..at];
                let whole =
                    !before.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.');
                if whole && !before.ends_with("fn ") {
                    *out += 1;
                }
            }
        }
    }
}

/// The number of call sites that raise a modal surface. Raise it only with a row above.
const OVERLAY_SITES: usize = 63;

#[test]
fn every_dialog_the_code_defines_is_swept() {
    let mut sites = 0;
    overlay_sites(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view"),
        &mut sites,
    );
    assert_eq!(sites, OVERLAY_SITES, "a modal surface was added or removed");
    let mut seen = BTreeSet::new();
    for (name, _) in crate::state::scenes() {
        let dir = temp_dir("frames-all");
        let runtime = scene_runtime(name, &dir);
        if let Some(root) = top_dialog(&runtime) {
            let key = key_of(&runtime.scene().hits[root]);
            if !(key.starts_with("page.surface.") || key == "settings.surface") {
                seen.insert(key.to_owned());
            }
        }
    }
    let listed: BTreeSet<String> = FRAMED
        .iter()
        .chain(POPOVERS)
        .chain(EXCEPTIONS)
        .map(|key| (*key).to_owned())
        .collect();
    assert_eq!(seen, listed, "dialogs the scenes open and dialogs listed");
}

// ---- The sweep must be able to fail: one case per invariant. ----

/// What a bad dialog does wrong.
#[derive(Clone, Copy, Default)]
struct Bad {
    open: bool,
    /// Escape and Enter do not close it.
    deaf: bool,
    /// No modal layer, so Tab walks out.
    porous: bool,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "the view signature is the runtime's"
)]
fn bad_view(bad: &Bad, _: &mut lumen_framework::Cx<Bad>) -> El {
    let button = |key: &str, top: f32| {
        El::text("x", 13.0, Color::rgba(0, 0, 0, 255))
            .key(key)
            .size(Size::Fixed(60.0), Size::Fixed(24.0))
            .absolute(10.0, top)
            .focusable(true)
    };
    let mut root = col()
        .size(Size::Fixed(400.0), Size::Fixed(300.0))
        .child(button("page.opener", 0.0).on_press(|_: &mut Bad| {}));
    if bad.open {
        let panel = col()
            .key("bad.dialog")
            .role("dialog")
            .size(Size::Fixed(200.0), Size::Fixed(100.0))
            .absolute(50.0, 50.0)
            .layer(if bad.porous { 0 } else { 40 })
            .child(button("bad.cancel", 10.0).on_press(|s: &mut Bad| s.open = s.deaf));
        root = root.child(panel.modal());
    }
    root
}

fn bad_spec() -> AppSpec<Bad> {
    AppSpec::new("bad", (400.0, 300.0), Bad::default, bad_view).on_key(|s, key| {
        if key == KeyInput::Escape && !s.deaf {
            s.open = false;
        }
    })
}

fn bad_runtime(bad: Bad) -> Runtime<Bad> {
    lumen_framework::install_renderer_measure();
    let mut runtime = Runtime::new(bad, bad_view, (400.0, 300.0), Env::default());
    runtime.frame(0.0);
    runtime
}

#[test]
fn broken_keys_and_focus_are_caught() {
    let spec = bad_spec();
    let good = Bad {
        open: true,
        ..Bad::default()
    };
    let deaf = Bad { deaf: true, ..good };
    let porous = Bad {
        porous: true,
        ..good
    };
    assert!(escape_violations(&spec, &mut bad_runtime(good), "bad.dialog").is_empty());
    assert!(!escape_violations(&spec, &mut bad_runtime(deaf), "bad.dialog").is_empty());
    let enter = |bad: Bad| {
        enter_violations(
            &spec,
            &mut bad_runtime(bad),
            &mut bad_runtime(bad),
            "bad.dialog",
        )
    };
    assert!(enter(good).is_empty());
    assert!(!enter(deaf).is_empty());
    assert!(!trap_violations(&spec, &mut bad_runtime(porous), "bad.dialog").is_empty());
    let mut home = bad_runtime(Bad::default());
    let lost = return_violations(&spec, &mut home, "bad.dialog", |s| {
        s.open = true;
        s.porous = true;
    });
    assert!(!lost.is_empty(), "focus return");
}

fn hit(key: &str, role: &str, x: f32, y: f32, w: f32, h: f32) -> HitTarget {
    let mut hit = HitTarget::new(lumen_framework::Rect::new(x, y, w, h)).with_key(key);
    hit.role = Some(role.into());
    hit.press = true;
    hit.focusable = true;
    hit
}

/// A dialog of the frame's width holding `children`.
fn hand_built(width: f32, children: Vec<HitTarget>) -> Vec<HitTarget> {
    let mut hits = vec![hit("mine.dialog", "dialog", 0.0, 0.0, width, 300.0)];
    for mut child in children {
        child.parent.get_or_insert(0);
        hits.push(child);
    }
    hits
}

#[test]
fn a_hand_built_dialog_is_caught() {
    let title = || hit("frame.title", "text", 24.0, 24.0, 100.0, 24.0);
    let caught = |hits: &[HitTarget], what: &str| {
        let found = layout_violations(hits, 0);
        assert!(found.iter().any(|f| f.contains(what)), "{what}: {found:?}");
    };
    caught(&hand_built(473.0, vec![title()]), "width 473");
    caught(&hand_built(520.0, vec![]), "no frame.title");
    let off = hit("frame.title", "text", 16.0, 16.0, 100.0, 24.0);
    caught(&hand_built(520.0, vec![off]), "title at 16,16");
    let close = hit("mine.close", "button", 480.0, 4.0, CLOSE_SIZE, CLOSE_SIZE);
    caught(&hand_built(520.0, vec![title(), close]), "close mine.close");
    let loose = hit("mine.save", "button", 400.0, 260.0, 96.0, 24.0);
    caught(
        &hand_built(520.0, vec![title(), loose]),
        "outside frame.footer",
    );
    let mut row = hit("frame.footer", "group", 24.0, 250.0, 472.0, 32.0);
    row.press = false;
    let button = |key: &str, x: f32| {
        let mut button = hit(key, "button", x, 250.0, 80.0, 32.0);
        button.parent = Some(1);
        button
    };
    let wrong = vec![
        row.clone(),
        button("mine.save", 300.0),
        button("mine.cancel", 416.0),
    ];
    caught(&hand_built(520.0, wrong), "footer order");
    caught(
        &hand_built(520.0, vec![row, button("mine.save", 380.0)]),
        "footer inset 60",
    );
    let action = hit("mine.run", "button", 24.0, 60.0, 80.0, 24.0);
    let dialog = hand_built(520.0, vec![title(), action]);
    assert!(
        focus_violations(&dialog, 0, Some("mine.run"))
            .iter()
            .any(|f| f.contains("action"))
    );
    assert!(!focus_violations(&dialog, 0, None).is_empty());
    let mut page = hand_built(900.0, vec![]);
    page[0].key = Some("page.surface.mine".into());
    assert!(!page_violations(&page, 0).is_empty());
}

/// The paste dialog does what its focused button says: Enter on opening inserts, and the
/// arrows move the focus Enter presses, in the order the buttons stand.
#[test]
fn paste_dialog_keys_run_the_focused_choice() {
    use KeyInput::{Enter, Left, Right};
    let spec = crate::app_spec();
    let cases: [(&[KeyInput], &str, bool, bool); 4] = [
        (&[], "paste.insert", true, false),
        (&[Right], "paste.save", true, true),
        (&[Left], "paste.cancel", false, false),
        (&[Right, Right], "paste.cancel", false, false),
    ];
    for (arrows, button, drafted, saved) in cases {
        let dir = temp_dir("frames-paste");
        let mut runtime = scene_runtime("large-paste", &dir);
        let before = runtime.state().composer().draft.len();
        for arrow in arrows {
            press_named_key(&spec, &mut runtime, arrow.clone());
        }
        assert_eq!(runtime.focused_key(), Some(button), "{arrows:?}");
        press_named_key(&spec, &mut runtime, Enter);
        assert!(!open(&runtime, "paste.dialog"), "{button}");
        let state = runtime.state();
        assert_eq!(state.composer().draft.len() > before, drafted, "{button}");
        let files = std::fs::read_dir(state.data_dir().join("pastes")).map_or(0, Iterator::count);
        assert_eq!(files > 0, saved, "{button}");
    }
}

/// A dialog whose own field takes the typing opens with focus on that field, so Enter does
/// what the field shows and never presses a way out that would drop the words.
#[test]
fn an_app_drawn_field_that_takes_the_typing_has_the_focus() {
    let spec = crate::app_spec();
    for (scene, field, dialog, stays) in [
        (
            "automations-editor",
            "automation.field.name",
            "automations.editor",
            true,
        ),
        ("workspace-board", "board.prompt", "board.panel", false),
    ] {
        let dir = temp_dir("frames-drawn");
        let mut runtime = scene_runtime(scene, &dir);
        assert_eq!(runtime.focused_key(), Some(field), "{scene}");
        press_named_key(&spec, &mut runtime, KeyInput::Enter);
        if stays {
            assert!(open(&runtime, dialog), "{scene}: Enter dropped the editor");
        }
    }
}
