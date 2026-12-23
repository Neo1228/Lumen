//! X11: window focus and the global kill-switch chord (a passive key grab on the root window).
//!
//! Wayland compositors do not let an application grab keys, so there the chord only works
//! inside Lumen and `Err` says so.

use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, GrabMode, ModMask,
};
use x11rb::rust_connection::RustConnection;

use crate::action::KeyChord;

/// Ask the window manager to focus the first window whose class is `app` (XWayland apps too).
pub(crate) fn activate(app: &str) -> Result<(), String> {
    let fail = |err: &dyn std::fmt::Display| format!("cannot focus {app}: {err}");
    let (connection, screen) = x11rb::connect(None).map_err(|err| fail(&err))?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or_else(|| fail(&"no X screen"))?
        .root;
    let atom = |name: &str| {
        connection
            .intern_atom(false, name.as_bytes())
            .map_err(|err| fail(&err))?
            .reply()
            .map(|reply| reply.atom)
            .map_err(|err| fail(&err))
    };
    let clients = connection
        .get_property(
            false,
            root,
            atom("_NET_CLIENT_LIST")?,
            AtomEnum::WINDOW,
            0,
            u32::MAX,
        )
        .map_err(|err| fail(&err))?
        .reply()
        .map_err(|err| fail(&err))?;
    let window = clients
        .value32()
        .into_iter()
        .flatten()
        .find(|&window| {
            // WM_CLASS holds the instance and class names, each ending in a zero byte.
            connection
                .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 1024)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|class| {
                    class
                        .value
                        .split(|&byte| byte == 0)
                        .any(|name| name.eq_ignore_ascii_case(app.as_bytes()))
                })
        })
        .ok_or_else(|| fail(&"no window of that class"))?;
    // Source 2 marks a pager-like request, which window managers honour without stealing rules.
    let request = ClientMessageEvent::new(32, window, atom("_NET_ACTIVE_WINDOW")?, [2, 0, 0, 0, 0]);
    connection
        .send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            request,
        )
        .map_err(|err| fail(&err))?;
    connection.flush().map_err(|err| fail(&err))
}

/// X keysym of a normalised key name.
fn keysym(key: &str) -> Option<u32> {
    let mut chars = key.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return ch.is_ascii_graphic().then_some(u32::from(ch));
    }
    match key {
        "escape" => Some(0xff1b),
        "space" => Some(0x20),
        _ => key
            .strip_prefix('f')
            .and_then(|number| number.parse::<u32>().ok())
            .filter(|number| (1..=12).contains(number))
            .map(|number| 0xffbd + number),
    }
}

fn grab(chord: &KeyChord) -> Result<RustConnection, String> {
    let fail = |err: &dyn std::fmt::Display| format!("global stop hotkey: {err}");
    let wanted = keysym(&chord.key).ok_or_else(|| fail(&"unsupported key"))?;
    let (connection, screen) = x11rb::connect(None).map_err(|err| fail(&err))?;
    let setup = connection.setup();
    let root = setup
        .roots
        .get(screen)
        .ok_or_else(|| fail(&"no X screen"))?
        .root;
    let (first, last) = (setup.min_keycode, setup.max_keycode);
    let mapping = connection
        .get_keyboard_mapping(first, last - first + 1)
        .map_err(|err| fail(&err))?
        .reply()
        .map_err(|err| fail(&err))?;
    let per_key = usize::from(mapping.keysyms_per_keycode.max(1));
    let code = mapping
        .keysyms
        .chunks(per_key)
        .zip(first..=last)
        .find_map(|(symbols, code)| (symbols.first() == Some(&wanted)).then_some(code))
        .ok_or_else(|| fail(&"the keyboard has no such key"))?;
    let mut mask = ModMask::default();
    // As inside Lumen, `cmd` means control outside macOS.
    if chord.modifiers.control || chord.modifiers.meta {
        mask |= ModMask::CONTROL;
    }
    if chord.modifiers.shift {
        mask |= ModMask::SHIFT;
    }
    if chord.modifiers.alt {
        mask |= ModMask::M1;
    }
    // Caps Lock and Num Lock are part of the grab state, so grab every combination.
    for locks in [
        ModMask::default(),
        ModMask::LOCK,
        ModMask::M2,
        ModMask::LOCK | ModMask::M2,
    ] {
        connection
            .grab_key(
                false,
                root,
                mask | locks,
                code,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .map_err(|err| fail(&err))?
            .check()
            .map_err(|err| fail(&err))?;
    }
    Ok(connection)
}

/// Engage the kill switch whenever `chord` is pressed. The first call fixes the chord.
pub(crate) fn watch_kill_chord(chord: &KeyChord, kill_file: &Path) -> Result<(), String> {
    static STARTED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    STARTED
        .get_or_init(|| {
            let (ready, started) = mpsc::channel();
            let chord = chord.clone();
            let kill_file = kill_file.to_path_buf();
            thread::Builder::new()
                .name("lumen-kill-switch".to_owned())
                .spawn(move || {
                    let connection = match grab(&chord) {
                        Ok(connection) => connection,
                        Err(err) => {
                            // The receiver only goes away when the caller stopped waiting.
                            let _ = ready.send(Err(err));
                            return;
                        }
                    };
                    let _ = ready.send(Ok(()));
                    while let Ok(event) = connection.wait_for_event() {
                        if matches!(event, Event::KeyPress(_))
                            && crate::settings::write_private(&kill_file, b"engaged\n").is_err()
                        {
                            // The pane's stop button still works.
                        }
                    }
                })
                .map_err(|err| format!("global stop hotkey: {err}"))?;
            started
                .recv_timeout(Duration::from_secs(2))
                .map_err(|err| format!("global stop hotkey: {err}"))?
        })
        .clone()
}
