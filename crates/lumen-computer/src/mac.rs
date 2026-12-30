//! In-process macOS input through Quartz events, and the global kill-switch hotkey.
//!
//! Events are built and posted without spawning a helper, so an action costs microseconds
//! instead of a process start. Posting needs the Accessibility grant.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use core_foundation::base::TCFType;
use core_foundation::propertylist::{create_data, kCFPropertyListXMLFormat_v1_0};
use core_foundation::runloop::CFRunLoop;
use core_foundation::string::CFString;
use core_graphics::base::kCGImageAlphaNoneSkipLast;
use core_graphics::color_space::CGColorSpace;
use core_graphics::context::{CGContext, CGInterpolationQuality};
use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CGMouseButton, CallbackResult, EventField, ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_graphics::image::CGImage;
use core_graphics::window::{kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly};

use crate::action::{Button, KeyChord, Modifiers};
use crate::mask::{self, Listed, PixelRect};

/// Pause between the events of one gesture so the target sees them in order.
const STEP: Duration = Duration::from_millis(8);
/// Intermediate positions of a drag.
const DRAG_STEPS: u32 = 12;
/// UTF-16 units per keyboard event (the documented limit of one event's string).
const TYPE_CHUNK: usize = 20;
const KEY_RETURN: u16 = 36;
const KEY_TAB: u16 = 48;

/// Bounds `(x, y, width, height)` of every display in logical points, main display first.
pub(crate) fn displays() -> Vec<(f64, f64, f64, f64)> {
    let main = CGDisplay::main();
    let others = CGDisplay::active_displays().unwrap_or_default();
    std::iter::once(main.id)
        .chain(others.into_iter().filter(|id| *id != main.id))
        .map(|id| {
            let bounds = CGDisplay::new(id).bounds();
            (
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            )
        })
        .collect()
}

/// Pixels of the main display, or of `area` (global points) when it lies on one display.
///
/// `None` when the system refuses, so the caller can fall back to `screencapture`.
pub(crate) fn grab(area: Option<(f64, f64, f64, f64)>) -> Option<CGImage> {
    let Some((x, y, width, height)) = area else {
        return CGDisplay::main().image();
    };
    let ids = CGDisplay::active_displays().ok()?;
    ids.into_iter().find_map(|id| {
        let display = CGDisplay::new(id);
        let bounds = display.bounds();
        let (left, top) = (x - bounds.origin.x, y - bounds.origin.y);
        let inside = left >= 0.0
            && top >= 0.0
            && left + width <= bounds.size.width
            && top + height <= bounds.size.height;
        if !inside {
            return None;
        }
        display.image_for_rect(CGRect::new(
            &CGPoint::new(left, top),
            &CGSize::new(width, height),
        ))
    })
}

/// The windows on screen, front to back.
pub(crate) fn windows() -> Option<Vec<Listed>> {
    let list = CGDisplay::window_list_info(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
        None,
    )?;
    // The list holds only property-list values, and writing it out is the way
    // to read it without raw dictionary access.
    let data = create_data(
        list.as_concrete_TypeRef().cast(),
        kCFPropertyListXMLFormat_v1_0,
    )
    .ok()?;
    mask::from_window_list(std::str::from_utf8(data.bytes()).ok()?)
}

/// Scale `image` to `width` x `height` with Core Graphics, blank `masked` and
/// encode it as a fast PNG.
pub(crate) fn encode_png(
    image: &CGImage,
    width: u32,
    height: u32,
    masked: &[PixelRect],
) -> Result<Vec<u8>, String> {
    let (w, h) = (width as usize, height as usize);
    let mut context = CGContext::create_bitmap_context(
        None,
        w,
        h,
        8,
        w * 4,
        &CGColorSpace::create_device_rgb(),
        kCGImageAlphaNoneSkipLast,
    );
    context.set_interpolation_quality(CGInterpolationQuality::CGInterpolationQualityMedium);
    context.draw_image(
        CGRect::new(
            &CGPoint::new(0.0, 0.0),
            &CGSize::new(f64::from(width), f64::from(height)),
        ),
        image,
    );
    let mut rgb: Vec<u8> = context
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[red, green, blue, _]| [red, green, blue])
        .collect();
    mask::paint(&mut rgb, width, masked);
    let mut bytes = Vec::with_capacity(rgb.len() / 4);
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgb))
        .map_err(|err| format!("screenshot encoding: {err}"))?;
    Ok(bytes)
}

fn source() -> Result<CGEventSource, String> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|()| "cannot create a Quartz event source".to_owned())
}

fn flags(modifiers: Modifiers) -> CGEventFlags {
    let mut flags = CGEventFlags::CGEventFlagNull;
    for (on, flag) in [
        (modifiers.meta, CGEventFlags::CGEventFlagCommand),
        (modifiers.control, CGEventFlags::CGEventFlagControl),
        (modifiers.alt, CGEventFlags::CGEventFlagAlternate),
        (modifiers.shift, CGEventFlags::CGEventFlagShift),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

fn mouse(
    kind: CGEventType,
    at: CGPoint,
    button: CGMouseButton,
    modifiers: Modifiers,
    click_state: i64,
) -> Result<(), String> {
    let event = CGEvent::new_mouse_event(source()?, kind, at, button)
        .map_err(|()| "cannot create a mouse event".to_owned())?;
    event.set_flags(flags(modifiers));
    event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
    event.post(CGEventTapLocation::HID);
    thread::sleep(STEP);
    Ok(())
}

fn kinds(button: Button) -> (CGMouseButton, CGEventType, CGEventType, CGEventType) {
    match button {
        Button::Left => (
            CGMouseButton::Left,
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGEventType::LeftMouseDragged,
        ),
        Button::Right => (
            CGMouseButton::Right,
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGEventType::RightMouseDragged,
        ),
        Button::Middle => (
            CGMouseButton::Center,
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGEventType::OtherMouseDragged,
        ),
    }
}

/// Move the pointer, and fail when it did not move (input is dropped without Accessibility).
pub(crate) fn move_to(x: f64, y: f64) -> Result<(), String> {
    let at = CGPoint::new(x, y);
    mouse(
        CGEventType::MouseMoved,
        at,
        CGMouseButton::Left,
        Modifiers::NONE,
        0,
    )?;
    let now = CGEvent::new(source()?)
        .map_err(|()| "cannot read the pointer position".to_owned())?
        .location();
    if (now.x - x).abs() > 2.0 || (now.y - y).abs() > 2.0 {
        return Err(format!(
            "the pointer stayed at {:.0},{:.0} instead of {x:.0},{y:.0}: the point is off screen or \
             Accessibility permission is missing (System Settings > Privacy & Security)",
            now.x, now.y
        ));
    }
    Ok(())
}

pub(crate) fn click(
    x: f64,
    y: f64,
    button: Button,
    count: u8,
    modifiers: Modifiers,
) -> Result<(), String> {
    move_to(x, y)?;
    let (cg, down, up, _) = kinds(button);
    let at = CGPoint::new(x, y);
    for state in 1..=i64::from(count.clamp(1, 3)) {
        mouse(down, at, cg, modifiers, state)?;
        mouse(up, at, cg, modifiers, state)?;
    }
    Ok(())
}

pub(crate) fn drag(
    from: (f64, f64),
    to: (f64, f64),
    button: Button,
    modifiers: Modifiers,
    stopped: impl Fn() -> Option<String>,
) -> Result<(), String> {
    move_to(from.0, from.1)?;
    let (cg, down, up, dragged) = kinds(button);
    mouse(down, CGPoint::new(from.0, from.1), cg, modifiers, 1)?;
    let mut last = from;
    let mut outcome = Ok(());
    for step in 1..=DRAG_STEPS {
        if let Some(reason) = stopped() {
            outcome = Err(reason);
            break;
        }
        let t = f64::from(step) / f64::from(DRAG_STEPS);
        last = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        outcome = mouse(dragged, CGPoint::new(last.0, last.1), cg, modifiers, 1);
        if outcome.is_err() {
            break;
        }
    }
    // Always release, even when stopped, so no button stays held.
    mouse(up, CGPoint::new(last.0, last.1), cg, modifiers, 1)?;
    outcome
}

/// Scroll by lines at a point. Positive `delta_y` scrolls down, positive `delta_x` right.
pub(crate) fn scroll(x: f64, y: f64, delta_x: i32, delta_y: i32) -> Result<(), String> {
    move_to(x, y)?;
    let event = CGEvent::new_scroll_event(
        source()?,
        ScrollEventUnit::LINE,
        2,
        -delta_y.clamp(-100, 100),
        -delta_x.clamp(-100, 100),
        0,
    )
    .map_err(|()| "cannot create a scroll event".to_owned())?;
    event.post(CGEventTapLocation::HID);
    Ok(())
}

/// The product posts to the session's input stream (`pid` is `None`), the path every
/// application handles: web views drop per-process events unless their window is key, and
/// dialogs drawn by helper processes never see them. A `pid` confines a test to one process.
fn key_event(
    pid: Option<i32>,
    code: u16,
    down: bool,
    held: CGEventFlags,
    text: Option<&[u16]>,
) -> Result<(), String> {
    let event = CGEvent::new_keyboard_event(source()?, code, down)
        .map_err(|()| "cannot create a keyboard event".to_owned())?;
    event.set_flags(held);
    if let Some(text) = text {
        event.set_string_from_utf16_unchecked(text);
    }
    match pid {
        Some(pid) => event.post_to_pid(pid),
        None => event.post(CGEventTapLocation::HID),
    }
    Ok(())
}

fn tap_key(
    pid: Option<i32>,
    code: u16,
    held: CGEventFlags,
    text: Option<&[u16]>,
) -> Result<(), String> {
    key_event(pid, code, true, held, text)?;
    key_event(pid, code, false, held, text)?;
    thread::sleep(STEP);
    Ok(())
}

/// One piece of typed text: a run of characters, or a key that must be pressed as a key.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(Vec<u16>),
    Key(u16),
}

/// Split text into events without cutting a surrogate pair.
pub(crate) fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut run: Vec<u16> = Vec::new();
    for ch in text.chars() {
        let key = match ch {
            '\n' => Some(KEY_RETURN),
            '\t' => Some(KEY_TAB),
            '\r' => continue,
            _ => None,
        };
        let full = key.is_some() || run.len() + ch.len_utf16() > TYPE_CHUNK;
        if full && !run.is_empty() {
            out.push(Piece::Text(std::mem::take(&mut run)));
        }
        if let Some(code) = key {
            out.push(Piece::Key(code));
        } else {
            run.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
        }
    }
    if !run.is_empty() {
        out.push(Piece::Text(run));
    }
    out
}

/// Type text; `check` gets the index of each piece and stops the typing when it fails.
pub(crate) fn type_text(
    pid: Option<i32>,
    text: &str,
    mut check: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    for (index, piece) in pieces(text).into_iter().enumerate() {
        check(index)?;
        let none = CGEventFlags::CGEventFlagNull;
        match piece {
            Piece::Key(code) => tap_key(pid, code, none, None)?,
            Piece::Text(units) => tap_key(pid, 0, none, Some(&units))?,
        }
    }
    Ok(())
}

/// ANSI virtual key code for a normalised key name.
pub(crate) fn key_code(key: &str) -> Option<u16> {
    const CODES: [(&str, u16); 72] = [
        ("a", 0),
        ("s", 1),
        ("d", 2),
        ("f", 3),
        ("h", 4),
        ("g", 5),
        ("z", 6),
        ("x", 7),
        ("c", 8),
        ("v", 9),
        ("b", 11),
        ("q", 12),
        ("w", 13),
        ("e", 14),
        ("r", 15),
        ("y", 16),
        ("t", 17),
        ("1", 18),
        ("2", 19),
        ("3", 20),
        ("4", 21),
        ("6", 22),
        ("5", 23),
        ("=", 24),
        ("9", 25),
        ("7", 26),
        ("-", 27),
        ("8", 28),
        ("0", 29),
        ("]", 30),
        ("o", 31),
        ("u", 32),
        ("[", 33),
        ("i", 34),
        ("p", 35),
        ("return", KEY_RETURN),
        ("l", 37),
        ("j", 38),
        ("'", 39),
        ("k", 40),
        (";", 41),
        ("\\", 42),
        (",", 43),
        ("/", 44),
        ("n", 45),
        ("m", 46),
        (".", 47),
        ("tab", KEY_TAB),
        ("space", 49),
        ("`", 50),
        ("delete", 51),
        ("escape", 53),
        ("f5", 96),
        ("f6", 97),
        ("f7", 98),
        ("f3", 99),
        ("f8", 100),
        ("f9", 101),
        ("f11", 103),
        ("f10", 109),
        ("f12", 111),
        ("home", 115),
        ("pageup", 116),
        ("f4", 118),
        ("end", 119),
        ("f2", 120),
        ("pagedown", 121),
        ("f1", 122),
        ("arrowleft", 123),
        ("arrowright", 124),
        ("arrowdown", 125),
        ("arrowup", 126),
    ];
    CODES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, code)| *code)
}

pub(crate) fn press(pid: Option<i32>, chord: &KeyChord) -> Result<(), String> {
    let held = flags(chord.modifiers);
    match key_code(&chord.key) {
        Some(code) => tap_key(pid, code, held, None),
        None => {
            let units: Vec<u16> = chord.key.encode_utf16().collect();
            tap_key(pid, 0, held, Some(&units))
        }
    }
}

struct Watch {
    code: u16,
    held: CGEventFlags,
    kill_file: PathBuf,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

fn on_key(event: &CGEvent) {
    let code = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
    let relevant = CGEventFlags::CGEventFlagCommand
        | CGEventFlags::CGEventFlagControl
        | CGEventFlags::CGEventFlagAlternate
        | CGEventFlags::CGEventFlagShift;
    let held = event.get_flags() & relevant;
    let watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(watch) = watch.as_ref()
        && i64::from(watch.code) == code
        && watch.held == held
        && crate::settings::write_private(&watch.kill_file, b"engaged\n").is_err()
    {
        // The pane's stop button still works; nothing else can be done from a key callback.
    }
}

/// Listen for `chord` in every application and engage the kill switch when it is pressed.
///
/// The listener is passive and starts once per process; later calls only update the chord.
pub(crate) fn watch_kill_chord(chord: &KeyChord, kill_file: &Path) -> Result<(), String> {
    let code = key_code(&chord.key)
        .ok_or_else(|| format!("kill switch key has no key code: {}", chord.key))?;
    *WATCH.lock().unwrap_or_else(PoisonError::into_inner) = Some(Watch {
        code,
        held: flags(chord.modifiers),
        kill_file: kill_file.to_path_buf(),
    });
    TAP.clone()
}

static TAP: LazyLock<Result<(), String>> = LazyLock::new(|| {
    let (ready, started) = std::sync::mpsc::channel();
    thread::Builder::new()
        .name("lumen-kill-switch".to_owned())
        .spawn(move || run_tap(&ready))
        .map_err(|err| format!("kill switch listener: {err}"))?;
    started
        .recv_timeout(Duration::from_secs(2))
        .map_err(|err| format!("kill switch listener: {err}"))?
});

fn run_tap(ready: &std::sync::mpsc::Sender<Result<(), String>>) {
    let denied = || Err("the global stop hotkey needs Accessibility permission".to_owned());
    let Ok(tap) = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::TailAppendEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::KeyDown],
        |_, _, event| {
            on_key(event);
            CallbackResult::Keep
        },
    ) else {
        // The receiver only goes away when the caller stopped waiting.
        let _ = ready.send(denied());
        return;
    };
    let Ok(source) = tap.mach_port().create_runloop_source(0) else {
        let _ = ready.send(denied());
        return;
    };
    // The default mode constant compares by value, so an equal string names the same mode.
    let mode = CFString::from_static_string("kCFRunLoopDefaultMode");
    CFRunLoop::get_current().add_source(&source, mode.as_concrete_TypeRef());
    tap.enable();
    let _ = ready.send(Ok(()));
    CFRunLoop::run_current();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_encoded_screenshot_is_blank_where_asked() {
        let source = CGContext::create_bitmap_context(
            None,
            4,
            2,
            8,
            16,
            &CGColorSpace::create_device_rgb(),
            kCGImageAlphaNoneSkipLast,
        );
        let image = source.create_image().unwrap();
        let masked = [PixelRect {
            x: 2,
            y: 0,
            width: 2,
            height: 1,
        }];
        let png = encode_png(&image, 4, 2, &masked).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels[..6], [0; 6]);
        assert_eq!(pixels[6..12], [96; 6]);
        assert_eq!(pixels[12..], [0; 12]);
    }

    #[test]
    fn typing_splits_at_keys_and_keeps_surrogate_pairs() {
        let text = format!("{}\u{1F600}\nb", "a".repeat(19));
        let got = pieces(&text);
        assert_eq!(got[0], Piece::Text(vec![u16::from(b'a'); 19]));
        assert_eq!(got[1], Piece::Text("\u{1F600}".encode_utf16().collect()));
        assert_eq!(got[2], Piece::Key(KEY_RETURN));
        assert_eq!(got.len(), 4);
        assert_eq!(key_code("."), Some(47));
        assert_eq!(key_code("f10"), Some(109));
    }
}

/// Checks against the real system, run by hand:
/// `cargo test -p lumen-computer live_ -- --ignored --nocapture`.
/// Nothing here moves the pointer or changes focus.
#[cfg(test)]
mod live {
    use super::*;
    use crate::{Computer, ComputerAction, TargetOs};
    use std::time::Instant;

    #[test]
    #[ignore = "captures the real screen and installs a real key listener"]
    fn live_screenshot_and_listener() {
        println!("displays: {:?}", displays());
        let computer = Computer::new(TargetOs::MacOs);
        for display in 1..=displays().len() {
            let started = Instant::now();
            let shot = computer
                .execute(&ComputerAction::Screenshot {
                    region: None,
                    display: u32::try_from(display).ok(),
                })
                .expect("screenshot");
            println!(
                "display {display}: {:?}x{:?} {} {} bytes in {:?}, mapping {:?}",
                shot.width,
                shot.height,
                shot.mime,
                shot.image.as_ref().map_or(0, Vec::len),
                started.elapsed(),
                shot.mapping
            );
        }
        let started = Instant::now();
        let kill = std::env::temp_dir().join("lumen-live-kill");
        let listener = watch_kill_chord(&KeyChord::parse("cmd+shift+.").expect("chord"), &kill);
        println!("kill listener: {listener:?} in {:?}", started.elapsed());
    }

    #[test]
    #[ignore = "moves the real pointer (and puts it back)"]
    fn live_pointer_reaches_every_display() {
        let read = || {
            CGEvent::new(source().expect("source"))
                .expect("event")
                .location()
        };
        let start = read();
        for (x, y, width, height) in displays() {
            move_to(x + width / 2.0, y + height / 2.0).expect("move");
            println!("reached {:.0},{:.0}", x + width / 2.0, y + height / 2.0);
        }
        move_to(start.x, start.y).expect("restore");
    }

    /// Posts to the process in `LUMEN_LIVE_PID` only, so no other application sees it.
    #[test]
    #[ignore = "needs a receiving process"]
    fn live_keyboard_to_one_process() {
        let pid: i32 = lumen_common::proc::login_env::var("LUMEN_LIVE_PID")
            .expect("LUMEN_LIVE_PID")
            .parse()
            .expect("pid");
        let started = Instant::now();
        type_text(Some(pid), "Lumen 한글 \u{1F600}\nz", |_| Ok(())).expect("type");
        println!("typed in {:?}", started.elapsed());
        press(Some(pid), &KeyChord::parse("cmd+shift+k").expect("chord")).expect("press");
        press(Some(pid), &KeyChord::parse("f10").expect("chord")).expect("press");
    }
}
