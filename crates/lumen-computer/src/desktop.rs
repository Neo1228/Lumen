//! Linux and Windows input, capture and window focus, in process.
//!
//! Input goes through `enigo` (X11, Wayland, Win32 `SendInput`) and capture and window
//! focus through `xcap`, so no helper program has to be installed.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use xcap::image::{RgbaImage, imageops};
use xcap::{Monitor, Window};

use crate::action::{Button, KeyChord, Modifiers};
use crate::mask::{self, Listed};

/// Pause between the events of one gesture so the target sees them in order.
const STEP: Duration = Duration::from_millis(8);
const DRAG_STEPS: i32 = 12;
/// Characters typed between two stop and focus checks.
const TYPE_CHUNK: usize = 40;

type Job = Box<dyn FnOnce(&mut Option<Enigo>) + Send>;

/// One thread owns the input connection: a portal or compositor asks the user once, not per call.
static INPUT: LazyLock<Mutex<mpsc::Sender<Job>>> = LazyLock::new(|| {
    let (jobs, queue) = mpsc::channel::<Job>();
    // If the thread cannot start, `queue` is dropped and every send reports it.
    let _ = thread::Builder::new()
        .name("lumen-desktop-input".to_owned())
        .spawn(move || {
            let mut enigo = None;
            for job in queue {
                // A backend that panics while connecting must not take the thread with it; the
                // caller sees its result channel close.
                if catch_unwind(AssertUnwindSafe(|| job(&mut enigo))).is_err() {
                    enigo = None;
                }
            }
        });
    Mutex::new(jobs)
});

fn input<T: Send + 'static>(
    work: impl FnOnce(&mut Enigo) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (done, result) = mpsc::channel();
    let job: Job = Box::new(move |slot| {
        use_physical_pixels();
        let outcome = match slot {
            Some(enigo) => work(enigo),
            None => connect()
                .map_err(|err| format!("cannot control this desktop: {err}"))
                .and_then(|mut enigo| {
                    let outcome = work(&mut enigo);
                    *slot = Some(enigo);
                    outcome
                }),
        };
        // The receiver only goes away when the caller stopped waiting.
        let _ = done.send(outcome);
    });
    INPUT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .send(job)
        .map_err(|err| format!("the input thread is not running: {err}"))?;
    result
        .recv_timeout(Duration::from_secs(60))
        .map_err(|err| format!("input did not finish: {err}"))?
}

/// Whether input goes to a Wayland compositor rather than an X server.
fn on_wayland() -> bool {
    cfg!(target_os = "linux") && lumen_common::proc::login_env::var_os("WAYLAND_DISPLAY").is_some()
}

/// `enigo` sends every event through each backend it opened, so a Wayland session with XWayland
/// would get everything twice: open the compositor alone, and X only when it offers no input
/// protocol (GNOME).
fn connect() -> Result<Enigo, enigo::NewConError> {
    if on_wayland() {
        let compositor = Settings {
            // Not a display name, so no X connection is made.
            x11_display: Some("disabled".to_owned()),
            ..Settings::default()
        };
        if let Ok(enigo) = Enigo::new(&compositor) {
            return Ok(enigo);
        }
    }
    Enigo::new(&Settings::default())
}

fn failed(err: impl std::fmt::Display) -> String {
    format!("input failed: {err}")
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "screen coordinates are far inside the i32 range"
)]
fn pixel(value: f64) -> i32 {
    value.round() as i32
}

fn mouse_button(button: Button) -> enigo::Button {
    match button {
        Button::Left => enigo::Button::Left,
        Button::Middle => enigo::Button::Middle,
        Button::Right => enigo::Button::Right,
    }
}

fn held_keys(modifiers: Modifiers) -> Vec<Key> {
    [
        (modifiers.control, Key::Control),
        (modifiers.alt, Key::Alt),
        (modifiers.shift, Key::Shift),
        (modifiers.meta, Key::Meta),
    ]
    .into_iter()
    .filter_map(|(on, key)| on.then_some(key))
    .collect()
}

/// Run `work` with the modifiers held, releasing them even when it fails.
fn holding(
    enigo: &mut Enigo,
    modifiers: Modifiers,
    work: impl FnOnce(&mut Enigo) -> Result<(), String>,
) -> Result<(), String> {
    let keys = held_keys(modifiers);
    let mut outcome = Ok(());
    for key in &keys {
        outcome = outcome.and_then(|()| enigo.key(*key, Direction::Press).map_err(failed));
    }
    let outcome = outcome.and_then(|()| work(enigo));
    for key in keys.iter().rev() {
        let released = enigo.key(*key, Direction::Release).map_err(failed);
        if outcome.is_ok() {
            released?;
        }
    }
    outcome
}

fn place(enigo: &mut Enigo, x: f64, y: f64) -> Result<(), String> {
    enigo
        .move_mouse(pixel(x), pixel(y), Coordinate::Abs)
        .map_err(failed)?;
    thread::sleep(STEP);
    Ok(())
}

pub(crate) fn move_to(x: f64, y: f64) -> Result<(), String> {
    input(move |enigo| place(enigo, x, y))
}

pub(crate) fn click(
    x: f64,
    y: f64,
    button: Button,
    count: u8,
    modifiers: Modifiers,
) -> Result<(), String> {
    input(move |enigo| {
        place(enigo, x, y)?;
        holding(enigo, modifiers, |enigo| {
            for _ in 0..count.clamp(1, 3) {
                enigo
                    .button(mouse_button(button), Direction::Click)
                    .map_err(failed)?;
                thread::sleep(STEP);
            }
            Ok(())
        })
    })
}

pub(crate) fn drag(
    from: (f64, f64),
    to: (f64, f64),
    button: Button,
    modifiers: Modifiers,
) -> Result<(), String> {
    input(move |enigo| {
        place(enigo, from.0, from.1)?;
        holding(enigo, modifiers, |enigo| {
            let button = mouse_button(button);
            enigo.button(button, Direction::Press).map_err(failed)?;
            let mut outcome = Ok(());
            for step in 1..=DRAG_STEPS {
                let t = f64::from(step) / f64::from(DRAG_STEPS);
                let x = from.0 + (to.0 - from.0) * t;
                let y = from.1 + (to.1 - from.1) * t;
                outcome = outcome.and_then(|()| place(enigo, x, y));
            }
            // Always release, so no button stays held.
            enigo.button(button, Direction::Release).map_err(failed)?;
            outcome
        })
    })
}

/// Positive `delta_y` scrolls down, positive `delta_x` right.
pub(crate) fn scroll(x: f64, y: f64, delta_x: i32, delta_y: i32) -> Result<(), String> {
    input(move |enigo| {
        place(enigo, x, y)?;
        for (length, axis) in [(delta_y, Axis::Vertical), (delta_x, Axis::Horizontal)] {
            if length != 0 {
                enigo
                    .scroll(length.clamp(-100, 100), axis)
                    .map_err(failed)?;
            }
        }
        Ok(())
    })
}

/// Type text; `check` runs before every chunk and stops the typing when it fails.
pub(crate) fn type_text(
    text: &str,
    mut check: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let chars: Vec<char> = text.chars().filter(|&ch| ch != '\r').collect();
    for chunk in chars.chunks(TYPE_CHUNK) {
        check()?;
        let chunk: String = chunk.iter().collect();
        input(move |enigo| {
            if !on_wayland() {
                return enigo.text(&chunk).map_err(failed);
            }
            // Wayland text goes through the input-method protocol, which silently drops it
            // unless the target enabled it. Virtual-keyboard keys always arrive.
            for ch in chunk.chars() {
                let key = match ch {
                    '\n' => Key::Return,
                    '\t' => Key::Tab,
                    other => Key::Unicode(other),
                };
                enigo.key(key, Direction::Click).map_err(failed)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn named_key(name: &str) -> Result<Key, String> {
    let mut chars = name.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return Ok(Key::Unicode(ch));
    }
    Ok(match name {
        "return" => Key::Return,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "delete" => Key::Backspace,
        "escape" => Key::Escape,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "arrowup" => Key::UpArrow,
        "arrowdown" => Key::DownArrow,
        "arrowleft" => Key::LeftArrow,
        "arrowright" => Key::RightArrow,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        other => return Err(format!("unknown key: {other}")),
    })
}

pub(crate) fn press(chord: &KeyChord) -> Result<(), String> {
    let key = named_key(&chord.key)?;
    let modifiers = chord.modifiers;
    input(move |enigo| {
        holding(enigo, modifiers, |enigo| {
            enigo.key(key, Direction::Click).map_err(failed)
        })
    })
}

/// The focused window's application name, when this desktop can tell.
pub(crate) fn focused_app() -> Option<String> {
    Window::all()
        .ok()?
        .into_iter()
        .find(|window| window.is_focused().unwrap_or(false))
        .and_then(|window| window.app_name().ok())
}

fn rect(monitor: &Monitor) -> Option<(f64, f64, f64, f64)> {
    Some((
        f64::from(monitor.x().ok()?),
        f64::from(monitor.y().ok()?),
        f64::from(monitor.width().ok()?),
        f64::from(monitor.height().ok()?),
    ))
}

/// Monitors, the primary one first.
fn monitors() -> Result<Vec<Monitor>, String> {
    use_physical_pixels();
    let mut monitors = Monitor::all().map_err(|err| format!("cannot list displays: {err}"))?;
    monitors.sort_by_key(|monitor| !monitor.is_primary().unwrap_or(false));
    Ok(monitors)
}

pub(crate) fn displays() -> Vec<(f64, f64, f64, f64)> {
    monitors()
        .map(|list| list.iter().filter_map(rect).collect())
        .unwrap_or_default()
}

/// A rectangle of the screen as `(x, y, width, height)`.
type Rect = (f64, f64, f64, f64);

/// Without this Windows reports scaled coordinates, so captures and clicks disagree.
pub(crate) fn use_physical_pixels() {
    #[cfg(windows)]
    {
        static AWARE: LazyLock<()> = LazyLock::new(|| {
            // Fails only when the process already chose an awareness, such as Lumen itself.
            let _ = enigo::set_dpi_awareness();
        });
        *AWARE;
    }
}

/// Whether the window with the keyboard focus is Lumen's; `None` when no
/// window reports focus.
pub(crate) fn focus_is_own() -> Option<bool> {
    let focused = Window::all()
        .ok()?
        .into_iter()
        .find(|window| window.is_focused().unwrap_or(false))?;
    Some(mask::is_own(
        focused.pid().ok()?,
        &focused.app_name().unwrap_or_default(),
    ))
}

/// The windows on screen, front to back. `None` where the system does not say
/// where they are, as on Wayland.
pub(crate) fn windows() -> Option<Vec<Listed>> {
    use_physical_pixels();
    let mut list: Vec<(i32, Listed)> = Vec::new();
    for window in Window::all().ok()? {
        if window.is_minimized().unwrap_or(false) {
            continue;
        }
        let place = |w: &Window| {
            Some((
                w.z().ok()?,
                Listed {
                    x: f64::from(w.x().ok()?),
                    y: f64::from(w.y().ok()?),
                    width: f64::from(w.width().ok()?),
                    height: f64::from(w.height().ok()?),
                    own: mask::is_own(w.pid().ok()?, &w.app_name().unwrap_or_default()),
                    occludes: true,
                },
            ))
        };
        // A window left out could be Lumen's: better to say nothing is known.
        list.push(place(&window)?);
    }
    list.sort_by_key(|(z, _)| std::cmp::Reverse(*z));
    Some(list.into_iter().map(|(_, window)| window).collect())
}

/// Pixels of the primary display, or of `area` on the display containing its corner, with the
/// screen rectangle they cover.
pub(crate) fn capture(area: Option<Rect>) -> Result<(RgbaImage, Rect), String> {
    let monitors = monitors()?;
    let inside = |monitor: &&Monitor| {
        area.is_none_or(|(x, y, ..)| {
            rect(monitor).is_some_and(|(left, top, width, height)| {
                x >= left && y >= top && x < left + width && y < top + height
            })
        })
    };
    let monitor = monitors
        .iter()
        .find(inside)
        .ok_or_else(|| "no display contains that area".to_owned())?;
    let full = rect(monitor).ok_or_else(|| "display size is unknown".to_owned())?;
    let image = monitor
        .capture_image()
        .map_err(|err| format!("screen capture failed: {err}"))?;
    let Some((x, y, width, height)) = area else {
        return Ok((image, full));
    };
    // A scaled display captures more pixels than its rectangle has screen units.
    let ratio = f64::from(image.width()) / full.2;
    let left = pixel((x - full.0) * ratio).max(0).unsigned_abs();
    let top = pixel((y - full.1) * ratio).max(0).unsigned_abs();
    let crop_w = pixel(width * ratio)
        .max(1)
        .unsigned_abs()
        .min(image.width().saturating_sub(left).max(1));
    let crop_h = pixel(height * ratio)
        .max(1)
        .unsigned_abs()
        .min(image.height().saturating_sub(top).max(1));
    let covered = (x, y, f64::from(crop_w) / ratio, f64::from(crop_h) / ratio);
    Ok((
        imageops::crop_imm(&image, left, top, crop_w, crop_h).to_image(),
        covered,
    ))
}

/// Scale to `width` x `height` and drop the alpha channel.
pub(crate) fn scaled_rgb(image: &RgbaImage, width: u32, height: u32) -> Vec<u8> {
    let rgb = |image: &RgbaImage| {
        image
            .pixels()
            .flat_map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]])
            .collect()
    };
    if (width, height) == image.dimensions() {
        rgb(image)
    } else {
        rgb(&imageops::resize(
            image,
            width,
            height,
            imageops::FilterType::Triangle,
        ))
    }
}
