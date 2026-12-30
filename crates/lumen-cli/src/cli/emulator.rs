//! `lumen emulator …`: list devices, attach one to the worktree and drive it.
//!
//! The work is done by [`lumen_platform::emulator`]; this file parses arguments, picks the
//! worktree key and prints the reference's result shapes (`--json` envelope or plain text).

use std::path::{Path, PathBuf};

use lumen_platform::emulator::{
    EmulatorError, Emulators, GesturePhase, GesturePoint, PermissionOp, Target,
};
use serde_json::{Value, json};

use super::{invalid_argument, spec};
use crate::error::CliError;

fn emulator_error(err: EmulatorError) -> CliError {
    CliError::coded(err.code, err.message)
}

fn positional_or_flag<'a>(parsed: &'a spec::Parsed, index: usize, flag: &str) -> Option<&'a str> {
    parsed
        .value(flag)
        .or_else(|| parsed.positionals.get(index).map(String::as_str))
}

fn required<'a>(
    parsed: &'a spec::Parsed,
    index: usize,
    flag: &str,
    what: &str,
) -> Result<&'a str, CliError> {
    positional_or_flag(parsed, index, flag)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| invalid_argument(format!("{what} is required")))
}

fn number(text: &str, name: &str) -> Result<f64, CliError> {
    let value: f64 = text
        .trim()
        .parse()
        .map_err(|_| invalid_argument(format!("{name} must be a number")))?;
    if !value.is_finite() {
        return Err(invalid_argument(format!("{name} must be a number")));
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(invalid_argument(format!("{name} must be between 0 and 1")));
    }
    Ok(value)
}

/// The worktree a command acts on: `--worktree`, else the checkout containing the current
/// directory (the nearest folder with a `.git`), else the current directory.
fn worktree_key(parsed: &spec::Parsed) -> Option<String> {
    if let Some(selector) = parsed
        .value("--worktree")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return (selector != "all").then(|| selector.to_owned());
    }
    let cwd = std::env::current_dir().ok()?;
    let mut dir: &Path = &cwd;
    loop {
        if dir.join(".git").exists() {
            return Some(dir.to_string_lossy().into_owned());
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => return Some(cwd.to_string_lossy().into_owned()),
        }
    }
}

fn gesture_points(raw: &str) -> Result<Vec<GesturePoint>, CliError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|_| invalid_argument("--points must be valid JSON"))?;
    let list = match &value {
        Value::Object(map) => map.get("points").unwrap_or(&Value::Null),
        other => other,
    };
    let Some(items) = list
        .as_array()
        .filter(|items| (2..=64).contains(&items.len()))
    else {
        return Err(invalid_argument(
            "--points must be an array of 2 to 64 touch points",
        ));
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let phase = match item.get("type").and_then(Value::as_str) {
                Some("begin") => GesturePhase::Begin,
                Some("move") => GesturePhase::Move,
                Some("end") => GesturePhase::End,
                _ => {
                    return Err(invalid_argument(format!(
                        "gesture point {index} type must be begin, move, or end"
                    )));
                }
            };
            let coordinate = |name: &str| -> Result<f64, CliError> {
                let value = item.get(name).and_then(Value::as_f64).ok_or_else(|| {
                    invalid_argument(format!("gesture point {index} {name} must be a number"))
                })?;
                number(&value.to_string(), &format!("points[{index}].{name}"))
            };
            Ok(GesturePoint {
                phase,
                x: coordinate("x")?,
                y: coordinate("y")?,
            })
        })
        .collect()
}

fn device_table(devices: &[lumen_platform::emulator::Device]) -> String {
    if devices.is_empty() {
        return "No emulator devices found.".to_owned();
    }
    devices
        .iter()
        .map(|d| {
            format!(
                "{:<8} {:<9} {}  ({})",
                d.backend.label(),
                d.state.label(),
                d.name,
                d.id
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn run(
    sub: &str,
    parsed: &spec::Parsed,
    dir: &Path,
    json_out: bool,
) -> Result<i32, CliError> {
    let emulators = Emulators::new(dir);
    let key = worktree_key(parsed);
    let worktree = key.clone().unwrap_or_default();
    let device = parsed
        .value("--device")
        .or_else(|| parsed.value("--emulator"));
    let target = Target {
        device,
        worktree: &worktree,
    };
    let emit = |value: Value, text: String| -> Result<i32, CliError> {
        if json_out {
            println!("{}", super::json_result(&value)?);
        } else {
            println!("{text}");
        }
        Ok(0)
    };
    match sub {
        "list" => {
            let rows = emulators.sessions_json(key.as_deref());
            let text = rows.as_array().map_or_else(String::new, |rows| {
                if rows.is_empty() {
                    "No emulator sessions attached.".to_owned()
                } else {
                    rows.iter()
                        .map(|row| {
                            format!(
                                "{}  {}  ({})",
                                row["backend"].as_str().unwrap_or(""),
                                row["name"].as_str().unwrap_or(""),
                                row["deviceUdid"].as_str().unwrap_or("")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            });
            emit(rows, text)
        }
        "devices" => {
            let devices = emulators.devices().map_err(emulator_error)?;
            let text = device_table(&devices);
            emit(json!(devices), text)
        }
        "attach" => {
            let wanted = positional_or_flag(parsed, 0, "--device").or(device);
            let session = emulators
                .attach(wanted, &worktree, parsed.has("--focus"))
                .map_err(emulator_error)?;
            let text = format!("Attached to {} ({})", session.name, session.device);
            emit(
                json!({ "info": session, "deviceUdid": session.device }),
                text,
            )
        }
        "kill" => {
            let session = emulators.kill(&target).map_err(emulator_error)?;
            emit(
                json!({ "deviceUdid": session.device }),
                format!("Killed {}", session.device),
            )
        }
        "shutdown" => {
            let session = emulators.shutdown(&target).map_err(emulator_error)?;
            emit(
                json!({ "deviceUdid": session.device }),
                format!("Shut down {}", session.device),
            )
        }
        "tap" | "type" | "gesture" | "button" | "rotate" | "exec" => {
            let (value, text) = input_command(sub, &emulators, &target, parsed)?;
            emit(value, text)
        }
        "install" | "launch" | "permissions" => {
            let (value, text) = app_command(sub, &emulators, &target, parsed)?;
            emit(value, text)
        }
        "ax" => {
            let tree = emulators.ax(&target).map_err(emulator_error)?;
            let text = serde_json::to_string_pretty(&tree).unwrap_or_default();
            emit(tree, text)
        }
        "logcat" => {
            let lines = match parsed.value("--lines") {
                Some(text) => Some(
                    text.trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| invalid_argument("--lines must be a positive integer"))?,
                ),
                None => None,
            };
            let rows = emulators.logcat(&target, lines).map_err(emulator_error)?;
            let text = if rows.is_empty() {
                "No logcat output.".to_owned()
            } else {
                rows.iter()
                    .map(|row| {
                        let prefix: Vec<&str> = ["timestamp", "level", "tag"]
                            .iter()
                            .filter_map(|key| row[*key].as_str())
                            .collect();
                        let message = row["message"].as_str().unwrap_or("");
                        if prefix.is_empty() {
                            message.to_owned()
                        } else {
                            format!("{}: {message}", prefix.join(" "))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            emit(json!(rows), text)
        }
        other => Err(invalid_argument(format!(
            "unknown emulator command '{other}'"
        ))),
    }
}

/// Taps, keys and commands sent to the attached device.
fn input_command(
    sub: &str,
    emulators: &Emulators,
    target: &Target<'_>,
    parsed: &spec::Parsed,
) -> Result<(Value, String), CliError> {
    match sub {
        "tap" => {
            let x = number(required(parsed, 0, "--x", "x")?, "x")?;
            let y = number(required(parsed, 1, "--y", "y")?, "y")?;
            emulators.tap(&target, x, y).map_err(emulator_error)?;
            Ok((json!({ "tapped": [x, y] }), format!("Tapped ({x}, {y})")))
        }
        "type" => {
            let text = positional_or_flag(parsed, 0, "--text")
                .ok_or_else(|| invalid_argument("text is required"))?;
            emulators.type_text(&target, text).map_err(emulator_error)?;
            Ok((
                json!({ "typed": text.chars().count() }),
                "Typed text".to_owned(),
            ))
        }
        "gesture" => {
            let raw = required(parsed, 0, "--points", "points")?;
            let points = gesture_points(raw)?;
            emulators
                .gesture(&target, &points)
                .map_err(emulator_error)?;
            Ok((
                json!({ "points": points.len() }),
                format!("Sent gesture with {} points", points.len()),
            ))
        }
        "button" => {
            let name = required(parsed, 0, "--name", "name")?;
            emulators.button(&target, name).map_err(emulator_error)?;
            Ok((json!({ "button": name }), format!("Pressed {name}")))
        }
        "rotate" => {
            let orientation = required(parsed, 0, "--orientation", "orientation")?;
            emulators
                .rotate(&target, orientation)
                .map_err(emulator_error)?;
            Ok((
                json!({ "orientation": orientation }),
                format!("Rotated {orientation}"),
            ))
        }
        "exec" => {
            let command = parsed
                .value("--command")
                .or_else(|| parsed.positionals.first().map(String::as_str))
                .ok_or_else(|| invalid_argument("exec requires --command"))?;
            let output = emulators.exec(&target, command).map_err(emulator_error)?;
            Ok((json!(output), output.trim_end().to_owned()))
        }
        other => Err(invalid_argument(format!(
            "unknown emulator command '{other}'"
        ))),
    }
}

/// Install, start and permit apps.
fn app_command(
    sub: &str,
    emulators: &Emulators,
    target: &Target<'_>,
    parsed: &spec::Parsed,
) -> Result<(Value, String), CliError> {
    match sub {
        "install" => {
            let path = required(parsed, 0, "--path", "apkPath")?;
            let resolved: PathBuf =
                std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
            let resolved = resolved.to_string_lossy().into_owned();
            emulators
                .install(&target, &resolved, parsed.has("--reinstall"))
                .map_err(emulator_error)?;
            Ok((
                json!({ "installed": resolved }),
                format!("Installed {resolved}"),
            ))
        }
        "launch" => {
            let package = required(parsed, 0, "--package", "package")?;
            emulators
                .launch(&target, package, parsed.value("--activity"))
                .map_err(emulator_error)?;
            Ok((
                json!({ "launched": package }),
                format!("Launched {package}"),
            ))
        }
        "permissions" => {
            let op_text = required(parsed, 0, "--op", "op")?;
            let op = PermissionOp::parse(op_text)
                .ok_or_else(|| invalid_argument("<op> must be grant, revoke, or reset"))?;
            let package = positional_or_flag(parsed, 1, "--package");
            let permission = positional_or_flag(parsed, 2, "--permission");
            if op == PermissionOp::Reset && (package.is_some() || permission.is_some()) {
                return Err(invalid_argument(
                    "reset does not accept package or permission",
                ));
            }
            if op != PermissionOp::Reset && permission.is_none() {
                return Err(invalid_argument(format!(
                    "<permission> is required for {}",
                    op.word()
                )));
            }
            if op != PermissionOp::Reset && package.is_none() {
                return Err(invalid_argument("--package is required"));
            }
            emulators
                .permissions(&target, op, package, permission)
                .map_err(emulator_error)?;
            let text = if op == PermissionOp::Reset {
                "Reset runtime permissions".to_owned()
            } else {
                format!("{} {}", op.word(), package.unwrap_or_default())
            };
            Ok((json!({ "op": op.word() }), text))
        }
        other => Err(invalid_argument(format!(
            "unknown emulator command '{other}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use lumen_common::testutil::TestDir;
    use lumen_platform::emulator::EmulatorSettings;

    use super::*;
    use crate::cli::run_with_data_dir;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn turned_off_in_settings_stops_every_command_before_any_tool_runs() {
        let data = TestDir::with_prefix("lumen-cli", "emulator-off");
        let off = EmulatorSettings {
            enabled: false,
            ..EmulatorSettings::default()
        };
        off.save(&data).expect("save settings");
        for command in [
            &["emulator", "devices"][..],
            &["emulator", "attach", "Pixel_8"][..],
            &["emulator", "tap", "0.5", "0.5"][..],
            &["emulator", "type", "hi"][..],
            &["emulator", "logcat"][..],
            &["emulator", "shutdown"][..],
        ] {
            let err = run_with_data_dir(&args(command), Some(&data)).expect_err("disabled");
            assert!(err.contains("emulator_disabled"), "{command:?} -> {err}");
        }
        // Listing the recorded sessions reads a file only and keeps working.
        assert_eq!(
            run_with_data_dir(&args(&["emulator", "list", "--json"]), Some(&data)),
            Ok(0)
        );
    }

    #[test]
    fn arguments_are_checked_before_a_device_is_touched() {
        let data = TestDir::with_prefix("lumen-cli", "emulator-args");
        for (command, want) in [
            (
                &["emulator", "tap", "1.5", "0.2"][..],
                "x must be between 0 and 1",
            ),
            (&["emulator", "tap", "0.5"][..], "y is required"),
            (&["emulator", "tap", "a", "b"][..], "x must be a number"),
            (&["emulator", "gesture", "not json"][..], "valid JSON"),
            (
                &[
                    "emulator",
                    "gesture",
                    "[{\"type\":\"begin\",\"x\":0.1,\"y\":0.1}]",
                ][..],
                "2 to 64",
            ),
            (
                &["emulator", "permissions", "bogus", "a", "b"][..],
                "grant, revoke, or reset",
            ),
            (
                &["emulator", "permissions", "grant", "com.x"][..],
                "<permission> is required",
            ),
            (
                &["emulator", "permissions", "reset", "com.x"][..],
                "reset does not accept",
            ),
            (
                &["emulator", "logcat", "--lines", "0"][..],
                "positive integer",
            ),
        ] {
            let err = run_with_data_dir(&args(command), Some(&data)).expect_err("usage error");
            assert!(err.contains(want), "{command:?} -> {err}");
        }
    }

    #[test]
    fn gesture_points_accept_an_array_or_an_object() {
        let raw = r#"[{"type":"begin","x":0.5,"y":0.8},{"type":"move","x":0.5,"y":0.4},{"type":"end","x":0.5,"y":0.2}]"#;
        let points = gesture_points(raw).expect("array");
        assert_eq!(points.len(), 3);
        assert_eq!(points[0].phase, GesturePhase::Begin);
        assert_eq!(points[2].phase, GesturePhase::End);
        let wrapped = format!("{{\"points\":{raw}}}");
        assert_eq!(gesture_points(&wrapped).expect("object").len(), 3);
        assert!(
            gesture_points(r#"[{"type":"swipe","x":0,"y":0},{"type":"end","x":0,"y":0}]"#).is_err()
        );
        assert!(
            gesture_points(r#"[{"type":"begin","x":2,"y":0},{"type":"end","x":0,"y":0}]"#).is_err()
        );
    }

    #[test]
    fn an_explicit_worktree_selector_is_the_key() {
        let spec_command = spec::find(&args(&["emulator", "list"])).expect("command").0;
        let parsed = spec::parse(spec_command, &args(&["--worktree", "/work/a"])).expect("parse");
        assert_eq!(worktree_key(&parsed).as_deref(), Some("/work/a"));
        let all = spec::parse(spec_command, &args(&["--worktree", "all"])).expect("parse");
        assert_eq!(worktree_key(&all), None);
    }
}
