// Headless/CLI printing module: `--tree`, `--a11y` and the `wrote ...` line go to stdout.
#![allow(clippy::print_stdout, reason = "this module's job is to print")]

use std::path::Path;
use std::time::{Duration, Instant};

use lumen_render::{render_headless, render_headless_translucent, write_png};
use lumen_ui::{Env, Runtime, Scene};

use crate::app::AppSpec;
use crate::input::KeyInput;
use crate::options::{Options, TreeTarget};
use crate::{RunError, ScriptError};

pub(crate) fn sync_theme<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    if let Some(theme_dark) = spec.theme_dark {
        let dark = theme_dark(runtime.state());
        if runtime.theme().dark != dark {
            runtime.set_theme(dark);
        }
    }
    if let Some(reduce_motion) = spec.reduce_motion {
        let reduced = reduce_motion(runtime.state());
        runtime.set_reduce_motion(reduced);
    }
    // A headless frame has no window to blur: the translucency the app asks for is taken as
    // granted so the snapshot shows the translucent fills.
    if let (Some(wants), Some(report)) = (spec.window_translucent, spec.on_window_glass) {
        let wanted = wants(runtime.state());
        report(runtime.state_mut_clean(), wanted);
    }
}

/// Whether the app asks for a translucent window (the snapshot then keeps its alpha).
fn translucent_wanted<S: 'static>(spec: &AppSpec<S>, runtime: &Runtime<S>) -> bool {
    spec.window_translucent
        .is_some_and(|wants| wants(runtime.state()))
}

pub(crate) fn run_headless<S: 'static>(
    spec: &AppSpec<S>,
    options: &Options,
) -> Result<(), RunError> {
    let env = Env {
        system_dark: true,
        scale: options.scale,
    };
    let runtime = prepare_headless((spec.state)(), spec, options)?;
    if let Some(failure) = spec.scene_failure.and_then(|check| check(runtime.state())) {
        return Err(RunError::SceneFailed(failure));
    }
    write_headless_outputs(spec, &runtime, options, env)
}

/// Run one scene in process, exactly as `--scene NAME --tree` does, over a state the caller
/// built (a hermetic data directory, say) instead of `AppSpec::state`. The returned runtime has
/// its final frame built: read `tree_text`, `scene` or `accessibility_tree` from it. Used by the
/// determinism tests that render every scene repeatedly under perturbed timing.
pub fn render_scene<S: 'static>(
    spec: &AppSpec<S>,
    state: S,
    scene: Option<&str>,
    size: (f32, f32),
    scale: f32,
) -> Result<Runtime<S>, RunError> {
    let options = Options {
        scene: scene.map(str::to_owned),
        size,
        scale,
        ..Options::default()
    };
    prepare_headless(state, spec, &options)
}

/// Everything a headless run does before it writes outputs: build the runtime over `state`,
/// apply the scene, the resize hook and the script, then pump ticks to the settled state.
fn prepare_headless<S: 'static>(
    state: S,
    spec: &AppSpec<S>,
    options: &Options,
) -> Result<Runtime<S>, RunError> {
    crate::host::install_renderer_measure();
    let env = Env {
        system_dark: true,
        scale: options.scale,
    };
    let mut runtime = Runtime::new(state, spec.view, options.size, env);
    if let Some(scene_name) = &options.scene {
        let mut found = false;
        for (name, modifier) in spec.scenes {
            if *name == scene_name {
                if let Some(before_scene) = spec.before_scene {
                    before_scene(runtime.state_mut());
                }
                modifier(runtime.state_mut());
                found = true;
                break;
            }
        }
        if !found {
            return Err(RunError::UnknownScene(scene_name.clone()));
        }
        if let Some(after_scene) = spec.after_scene {
            after_scene(runtime.state_mut());
        }
    }
    if let Some(on_resize) = spec.on_resize {
        on_resize(runtime.state_mut_clean(), options.size.0, options.size.1);
        runtime.mark_dirty();
    }
    sync_theme(spec, &mut runtime);
    runtime.frame(0.0);
    sync_focus_read(spec, &mut runtime);
    drain_announcements(spec, &mut runtime);
    if let Some(script) = &options.script {
        run_script(&mut runtime, spec, script)?;
    }
    pump_ticks(spec, &mut runtime);
    if let Some(at) = options.at
        && at > 0.0
    {
        advance_seconds(spec, &mut runtime, at);
        pump_ticks(spec, &mut runtime);
    }
    Ok(runtime)
}

/// Write the outputs a headless run was asked for (`--tree`, `--a11y`, `--snap`).
fn write_headless_outputs<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &Runtime<S>,
    options: &Options,
    env: Env,
) -> Result<(), RunError> {
    if let Some(tree) = &options.tree {
        match tree {
            TreeTarget::File(path) => std::fs::write(path, runtime.tree_text())?,
            TreeTarget::Stdout => print!("{}", runtime.tree_text()),
        }
    }
    if options.a11y {
        print!("{}", runtime.accessibility_tree());
    }
    if let Some(path) = &options.snap {
        snapshot(spec, runtime, path, env.scale)?;
    }
    Ok(())
}

/// Drain the app's announcement queue (`AppSpec::announce`) into the runtime.
fn drain_announcements<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    let Some(callback) = spec.announce else {
        return;
    };
    for note in callback(runtime.state_mut_clean()) {
        runtime.announce(&note.text, note.assertive);
    }
}

/// Mirror the runtime's current focus into app state (`AppSpec::focus_read`).
fn sync_focus_read<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    let Some(read) = spec.focus_read else {
        return;
    };
    let focused = runtime.focused_key().map(str::to_owned);
    read(runtime.state_mut_clean(), focused.as_deref());
}

/// Apply the app's pending focus request (`AppSpec::focus_request`).
fn apply_focus_request<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    let Some(request) = spec.focus_request else {
        return;
    };
    match request(runtime.state_mut_clean()) {
        Some(crate::FocusRequest::Key(key)) => {
            runtime.request_focus(&key);
        }
        Some(crate::FocusRequest::TreeId(id)) => {
            runtime.request_focus_id(id);
        }
        Some(crate::FocusRequest::Clear) => runtime.clear_focus(),
        None => {}
    }
}

/// A key to the focused text input, else the app's `on_key`.
fn deliver_key<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>, key: KeyInput) {
    if runtime.input_key(&key) {
        return;
    }
    if key == KeyInput::Enter
        && let Some((x, y)) = runtime.focused_center()
    {
        if let Some(on_move) = spec.on_pointer_move_changed {
            on_move(runtime.state_mut_clean(), x, y);
        }
        if runtime.activate_focused() {
            return;
        }
    }
    if let Some(on_key) = spec.on_key {
        on_key(runtime.state_mut_clean(), key);
        runtime.mark_dirty();
    }
}

fn key_named(name: &str) -> Option<KeyInput> {
    Some(match name {
        "Backspace" => KeyInput::Backspace,
        "Delete" => KeyInput::Delete,
        "Enter" => KeyInput::Enter,
        "Newline" => KeyInput::Newline,
        "Escape" => KeyInput::Escape,
        "Tab" => KeyInput::Tab,
        "BackTab" => KeyInput::BackTab,
        "Up" => KeyInput::Up,
        "Down" => KeyInput::Down,
        "Left" => KeyInput::Left,
        "Right" => KeyInput::Right,
        "Home" => KeyInput::Home,
        "End" => KeyInput::End,
        "PageUp" => KeyInput::PageUp,
        "PageDown" => KeyInput::PageDown,
        "SelectAll" => KeyInput::SelectAll,
        "Copy" => KeyInput::Copy,
        "Cut" => KeyInput::Cut,
        "Paste" => KeyInput::Paste,
        "Undo" => KeyInput::Undo,
        "Redo" => KeyInput::Redo,
        "CommandPalette" => KeyInput::CommandPalette,
        "QuickOpen" => KeyInput::QuickOpen,
        "JumpPalette" => KeyInput::JumpPalette,
        "OpenSettings" => KeyInput::OpenSettings,
        "NewSession" => KeyInput::NewSession,
        "CloseTab" => KeyInput::CloseTab,
        "ToggleSidebar" => KeyInput::ToggleSidebar,
        "ToggleInspector" => KeyInput::ToggleInspector,
        _ => return None,
    })
}

/// Script events for text entry: `text`, `key`, `preedit`, `commit`, `focus`.
fn text_event<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    kind: &str,
    event: &serde_json::Value,
) -> Result<(), ScriptError> {
    let field = |name: &'static str, event_name: &'static str| {
        event
            .get(name)
            .and_then(serde_json::Value::as_str)
            .ok_or(ScriptError::MissingField {
                event: event_name,
                needs: name,
            })
    };
    match kind {
        "text" => {
            let text = field("text", "text")?.to_owned();
            deliver_key(spec, runtime, KeyInput::Text(text));
        }
        "key" => {
            let name = field("key", "key")?;
            if matches!(name, "ContextMenu" | "Shift+F10") {
                crate::context_key::keyboard_context_menu(spec, runtime);
            } else {
                let key = key_named(name)
                    .ok_or_else(|| ScriptError::UnsupportedEvent(format!("key {name}")))?;
                deliver_key(spec, runtime, key);
            }
        }
        "preedit" => {
            let text = field("text", "preedit")?.to_owned();
            let cursor = event
                .get("cursor")
                .and_then(serde_json::Value::as_array)
                .and_then(|pair| {
                    Some((
                        pair.first()?.as_u64()? as usize,
                        pair.get(1)?.as_u64()? as usize,
                    ))
                });
            runtime.input_ime(&lumen_input::ImeEvent::Preedit { text, cursor });
        }
        "commit" => {
            let text = field("text", "commit")?.to_owned();
            runtime.input_ime(&lumen_input::ImeEvent::Commit(text));
        }
        _ => {
            let key = field("key", "focus")?;
            runtime.request_focus(key);
        }
    }
    Ok(())
}

const HEADLESS_TICK_BUDGET: Duration = Duration::from_millis(500);

const HEADLESS_TICK_POLL: Duration = Duration::from_millis(3);

const HEADLESS_TICK_MAX_ITERS: u32 = 192;

/// Most time one `pump_ticks` call spends waiting for `AppSpec::settle` work. Work that
/// finishes by itself lands long before this, even on a saturated machine; it only bounds a
/// hung worker so deterministic tooling cannot hang with it (the budget bounds a stuck
/// background worker, not normal work).
const HEADLESS_SETTLE_BUDGET: Duration = Duration::from_secs(20);

/// Pump `on_tick`/`busy` in headless mode until async state work settles.
///
/// Work that finishes by itself is awaited through `AppSpec::settle` with a generous bound that
/// has nothing to do with the machine's speed, so the result never depends on load. The
/// wall-clock budget and the iteration cap apply to what remains (a persistent ticker, such as a
/// live terminal) and are counted without the time spent settling.
pub(crate) fn pump_ticks<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>) {
    crate::context_key::deliver_queued_key(spec, runtime);
    if spec.on_tick.is_none() {
        apply_focus_request(spec, runtime);
        drain_announcements(spec, runtime);
        sync_theme(spec, runtime);
        if runtime.is_dirty() {
            runtime.frame(0.0);
        }
        sync_focus_read(spec, runtime);
        return;
    }
    let start = Instant::now();
    let mut settling = Duration::ZERO;
    let mut iterations = 0_u32;
    loop {
        let ticked = spec
            .on_tick
            .is_some_and(|tick| tick(runtime.state_mut_clean()));
        // Land what is in flight (and what its landing starts) before looking at `busy`.
        let settled = match spec.settle {
            Some(settle) => {
                let before = Instant::now();
                let left = HEADLESS_SETTLE_BUDGET.saturating_sub(settling);
                let waited = settle(runtime.state_mut_clean(), left);
                settling += before.elapsed();
                waited
            }
            None => false,
        };
        apply_focus_request(spec, runtime);
        drain_announcements(spec, runtime);
        sync_theme(spec, runtime);
        let busy = spec.busy.is_some_and(|busy| busy(runtime.state()));
        // The final tick can mutate state while reporting that work settled.
        // Always rebuild once after invoking the callback.
        runtime.mark_dirty();
        if !ticked && !busy && !settled {
            break;
        }
        if settled {
            // Landing work may start more; look again without spending the polling budget.
            if settling >= HEADLESS_SETTLE_BUDGET {
                break;
            }
            continue;
        }
        iterations += 1;
        if iterations >= HEADLESS_TICK_MAX_ITERS
            || start.elapsed().saturating_sub(settling) >= HEADLESS_TICK_BUDGET
        {
            break;
        }
        std::thread::sleep(HEADLESS_TICK_POLL);
    }
    sync_theme(spec, runtime);
    if runtime.is_dirty() {
        runtime.frame(0.0);
    }
    sync_focus_read(spec, runtime);
}

fn advance_seconds<S: 'static>(spec: &AppSpec<S>, runtime: &mut Runtime<S>, seconds: f64) {
    let mut remaining = seconds.max(0.0);
    let step = 1.0 / 60.0_f64;
    while remaining > 0.0001 {
        let dt = remaining.min(step);
        sync_theme(spec, runtime);
        runtime.frame(dt as f32);
        remaining -= dt;
    }
}

fn snapshot<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &Runtime<S>,
    path: &Path,
    scale: f32,
) -> Result<(), RunError> {
    let (w, h) = runtime.size();
    // A snapshot paints primitives only: hit targets and the debug tree are not
    // needed, so skip projecting them.
    let scene: Scene = runtime.scene().scaled_for_render(scale);
    let pixel_w = (w * scale).round().max(1.0) as u32;
    let pixel_h = (h * scale).round().max(1.0) as u32;
    let snap = if translucent_wanted(spec, runtime) {
        render_headless_translucent(&scene, pixel_w, pixel_h, None)?
    } else {
        render_headless(&scene, pixel_w, pixel_h)?
    };
    write_png(path, &snap)?;
    println!(
        "wrote {} ({}x{}, {} rects, {} text runs, {} hits)",
        path.display(),
        pixel_w,
        pixel_h,
        scene.rects.len(),
        scene.texts.len(),
        scene.hits.len()
    );
    Ok(())
}

/// Script event `{"type": "scroll", "key": K, "x": px | "by": px | "end": true}`:
/// set, nudge or max out the horizontal offset of the scroll container `K`.
pub(crate) fn scroll_event<S: 'static>(
    runtime: &mut Runtime<S>,
    event: &serde_json::Value,
) -> Result<(), ScriptError> {
    let key =
        event
            .get("key")
            .and_then(serde_json::Value::as_str)
            .ok_or(ScriptError::MissingField {
                event: "scroll",
                needs: "a key",
            })?;
    let region = runtime
        .scroll_region(key)
        .ok_or_else(|| ScriptError::ScrollContainerNotFound(key.to_owned()))?;
    let max = region.max_offset_x;
    let target = if event.get("end").and_then(serde_json::Value::as_bool) == Some(true) {
        max
    } else if let Some(x) = event.get("x").and_then(serde_json::Value::as_f64) {
        x as f32
    } else if let Some(by) = event.get("by").and_then(serde_json::Value::as_f64) {
        runtime.scroll_offset_x(key) + by as f32
    } else {
        return Err(ScriptError::MissingField {
            event: "scroll",
            needs: "x, by or end",
        });
    };
    runtime.set_scroll_x(key, target);
    Ok(())
}

/// `context`: the app's context handler at the centre of the keyed target.
fn context_event<S: 'static>(
    spec: &AppSpec<S>,
    runtime: &mut Runtime<S>,
    event: &serde_json::Value,
) -> Result<(), ScriptError> {
    let key =
        event
            .get("key")
            .and_then(serde_json::Value::as_str)
            .ok_or(ScriptError::MissingField {
                event: "context",
                needs: "a key",
            })?;
    let (x, y) = runtime
        .find(key)
        .ok_or_else(|| ScriptError::KeyNotFound(key.to_owned()))?;
    runtime.pointer_move(x, y);
    let hit = runtime.hit_at(x, y).and_then(|info| info.key);
    if let Some(on_context) = spec.on_context {
        on_context(runtime.state_mut_clean(), x, y, hit);
        runtime.mark_dirty();
    }
    apply_focus_request(spec, runtime);
    sync_theme(spec, runtime);
    runtime.frame(0.0);
    pump_ticks(spec, runtime);
    Ok(())
}

pub(crate) fn run_script<S: 'static>(
    runtime: &mut Runtime<S>,
    spec: &AppSpec<S>,
    path: &Path,
) -> Result<(), RunError> {
    let text = std::fs::read_to_string(path)?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(ScriptError::Json)?;
    let events = value
        .get("events")
        .and_then(serde_json::Value::as_array)
        .or_else(|| value.as_array())
        .ok_or(ScriptError::NotAnEventList)?;
    let mut last_focus: Option<Option<String>> = None;
    for event in events {
        let kind = event
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        match kind {
            "click" => {
                let key = event.get("key").and_then(serde_json::Value::as_str).ok_or(
                    ScriptError::MissingField {
                        event: "click",
                        needs: "a key",
                    },
                )?;
                let (x, y) = runtime
                    .find(key)
                    .ok_or_else(|| ScriptError::KeyNotFound(key.to_owned()))?;
                runtime.pointer_move(x, y);
                if let Some(on_hover) = spec.on_hover {
                    let hovered = runtime.hovered().map(str::to_owned);
                    on_hover(runtime.state_mut_clean(), hovered);
                    runtime.mark_dirty();
                }
                let hit = runtime.hit_at(x, y).and_then(|info| info.key);
                runtime.set_pointer_focus(x, y);
                if let Some(on_focus_change) = spec.on_focus_change {
                    let current = runtime.focused_key().map(str::to_owned);
                    if last_focus.as_ref() != Some(&current) {
                        last_focus = Some(current.clone());
                        on_focus_change(runtime.state_mut_clean(), current.as_deref());
                        runtime.mark_dirty();
                    }
                }
                if let Some(on_pointer_down) = spec.on_pointer_down {
                    on_pointer_down(runtime.state_mut_clean(), x, y, hit);
                    runtime.mark_dirty();
                }
                runtime.input_pointer_down(x, y, 1, false);
                runtime.pointer_down(x, y);
                let hit = runtime.hit_at(x, y).and_then(|info| info.key);
                if let Some(on_pointer_up) = spec.on_pointer_up {
                    on_pointer_up(runtime.state_mut_clean(), x, y, hit);
                    runtime.mark_dirty();
                }
                runtime.input_pointer_up(x, y, false);
                runtime.pointer_up(x, y);
                apply_focus_request(spec, runtime);
                drain_announcements(spec, runtime);
                sync_theme(spec, runtime);
                runtime.frame(0.0);
                pump_ticks(spec, runtime);
            }
            // A secondary click: the app's context handler at the centre of the target.
            "context" => context_event(spec, runtime, event)?,
            "scroll" => {
                scroll_event(runtime, event)?;
                drain_announcements(spec, runtime);
                sync_theme(spec, runtime);
                runtime.frame(0.0);
                pump_ticks(spec, runtime);
            }
            "text" | "key" | "preedit" | "commit" | "focus" => {
                text_event(spec, runtime, kind, event)?;
                apply_focus_request(spec, runtime);
                drain_announcements(spec, runtime);
                sync_theme(spec, runtime);
                runtime.frame(0.0);
                pump_ticks(spec, runtime);
            }
            "wait" => {
                let seconds = event
                    .get("seconds")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                advance_seconds(spec, runtime, seconds);
                pump_ticks(spec, runtime);
            }
            "frames" => {
                let count = event
                    .get("count")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1);
                for _ in 0..count {
                    sync_theme(spec, runtime);
                    runtime.frame(1.0 / 60.0);
                }
                pump_ticks(spec, runtime);
            }
            "snap" => {
                let path = event
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .ok_or(ScriptError::MissingField {
                        event: "snap",
                        needs: "a path",
                    })?;
                pump_ticks(spec, runtime);
                let scale = runtime.env().scale;
                snapshot(spec, runtime, Path::new(path), scale)?;
            }
            other => {
                return Err(ScriptError::UnsupportedEvent(other.to_owned()).into());
            }
        }
    }
    Ok(())
}
