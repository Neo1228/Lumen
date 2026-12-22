//! iOS Simulator through `xcrun simctl`.
//!
//! Covers what `simctl` offers: list, boot, shut down, install, launch, privacy, and a
//! passthrough of its read/set verbs. It offers no touch or keyboard injection, so `tap`, `type`,
//! `gesture`, `button`, `rotate` and `ax` are refused for iOS, see [`unsupported_input`].
//! Command reference: <https://developer.apple.com/documentation/xcode/running-your-app-in-simulator-or-on-a-device>
//! and `xcrun simctl help`.

use serde_json::Value;

use super::model::{Backend, Device, DeviceState, EmulatorError};

/// `xcrun simctl list devices -j`.
pub(super) fn list_args() -> Vec<String> {
    ["simctl", "list", "devices", "-j"]
        .iter()
        .map(|part| (*part).to_owned())
        .collect()
}

/// `iOS 17.2` from `com.apple.CoreSimulator.SimRuntime.iOS-17-2`.
fn runtime_label(identifier: &str) -> String {
    let tail = identifier.rsplit('.').next().unwrap_or(identifier);
    let mut parts = tail.splitn(2, '-');
    let family = parts.next().unwrap_or(tail);
    match parts.next() {
        Some(version) => format!("{family} {}", version.replace('-', ".")),
        None => family.to_owned(),
    }
}

/// iOS and iPadOS simulators from `simctl list devices -j`; watchOS, tvOS and visionOS runtimes
/// are skipped because the emulator commands target phones and tablets.
pub(super) fn parse_devices(json: &str) -> Result<Vec<Device>, EmulatorError> {
    let value: Value = serde_json::from_str(if json.trim().is_empty() { "{}" } else { json })
        .map_err(|err| EmulatorError::failed(format!("simctl printed unreadable JSON: {err}")))?;
    let mut devices = Vec::new();
    let Some(runtimes) = value.get("devices").and_then(Value::as_object) else {
        return Ok(devices);
    };
    for (runtime, list) in runtimes {
        let label = runtime_label(runtime);
        if !label.starts_with("iOS") {
            continue;
        }
        let Some(list) = list.as_array() else {
            continue;
        };
        for device in list {
            let Some(udid) = device.get("udid").and_then(Value::as_str) else {
                continue;
            };
            let name = device
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(udid)
                .to_owned();
            let state = match device.get("state").and_then(Value::as_str) {
                Some("Booted") => DeviceState::Booted,
                Some("Booting") => DeviceState::Booting,
                _ => DeviceState::Shutdown,
            };
            devices.push(Device {
                backend: Backend::Ios,
                id: udid.to_owned(),
                name,
                state,
                detail: label.clone(),
                available: device
                    .get("isAvailable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            });
        }
    }
    devices.sort_by(|a, b| {
        a.detail
            .cmp(&b.detail)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(devices)
}

/// The `simctl` verbs `lumen emulator exec` may pass through (the device is inserted after the
/// verb). Everything that changes app or device state through a documented verb is here; verbs
/// that take a shell (`spawn`) or erase data (`erase`, `delete`) are not.
pub(super) const EXEC_VERBS: &[&str] = &[
    "openurl",
    "ui",
    "status_bar",
    "location",
    "push",
    "privacy",
    "terminate",
    "uninstall",
    "listapps",
    "get_app_container",
    "addmedia",
    "pbcopy",
    "pbpaste",
    "getenv",
    "appinfo",
    "launch",
    "install",
];

/// `simctl <verb> <udid> <rest…>` for an `exec` command line already split into words.
pub(super) fn exec_args(udid: &str, words: &[String]) -> Result<Vec<String>, EmulatorError> {
    let verb = words
        .first()
        .ok_or_else(|| EmulatorError::failed("exec needs a command"))?;
    if !EXEC_VERBS.contains(&verb.as_str()) {
        return Err(EmulatorError::unsupported(format!(
            "`{verb}` is not an iOS simulator command lumen passes through. Allowed: {}.",
            EXEC_VERBS.join(", ")
        )));
    }
    let mut args = vec!["simctl".to_owned(), verb.clone(), udid.to_owned()];
    args.extend(words[1..].iter().cloned());
    Ok(args)
}

/// Split a command line on spaces, honouring single and double quotes.
pub(super) fn split_words(line: &str) -> Result<Vec<String>, EmulatorError> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for ch in line.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(ch);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => current.push(c),
        }
    }
    if quote.is_some() {
        return Err(EmulatorError::failed("unterminated quote in command"));
    }
    if started || !current.is_empty() {
        words.push(current);
    }
    Ok(words)
}

/// Why iOS refuses an input command.
pub(super) fn unsupported_input(what: &str) -> EmulatorError {
    EmulatorError::unsupported(format!(
        "{what} is not available for the iOS Simulator: `xcrun simctl` has no touch, keyboard, \
         button, rotation or accessibility command. Use an Android device for input, or drive \
         the Simulator window directly."
    ))
}

/// A permission service `simctl privacy` knows.
pub(super) fn is_privacy_service(name: &str) -> bool {
    matches!(
        name,
        "all"
            | "calendar"
            | "contacts-limited"
            | "contacts"
            | "location"
            | "location-always"
            | "photos-add"
            | "photos"
            | "media-library"
            | "microphone"
            | "motion"
            | "reminders"
            | "siri"
    )
}
