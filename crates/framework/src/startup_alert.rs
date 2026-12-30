//! The system message box for a launch that cannot open its window.

use crate::{AppSpec, RunError};

/// A launch from the desktop has no terminal to read, so a graphics failure gets a system
/// alert (the line on stderr is printed by [`run`] either way).
pub(crate) fn show<S: 'static>(spec: &AppSpec<S>, error: &RunError) {
    if !matches!(
        error,
        RunError::Surface(_) | RunError::Adapter(_) | RunError::Device(_) | RunError::Render(_)
    ) {
        return;
    }
    let cause = error.to_string();
    let (title, message) = spec.startup_failure.map_or_else(
        || {
            (
                spec.title.to_owned(),
                format!("Graphics setup failed. {cause}"),
            )
        },
        |text| text(&cause),
    );
    for alert in alert_commands(std::env::consts::OS, &title, &message) {
        #[allow(
            clippy::disallowed_methods,
            reason = "a system dialog program, run when the app cannot open a window"
        )]
        let mut command = std::process::Command::new(alert.program);
        command.args(&alert.args).envs(alert.env);
        if command.status().is_ok_and(|status| status.success()) {
            return;
        }
    }
}

/// A system program that shows one message box.
struct AlertCommand {
    program: &'static str,
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
}

/// The programs that can show the alert on `os`, in the order to try them. The texts travel as
/// arguments or environment values, never inside a script.
fn alert_commands(os: &str, title: &str, message: &str) -> Vec<AlertCommand> {
    let plain = |program, args: &[&str]| AlertCommand {
        program,
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: Vec::new(),
    };
    match os {
        "macos" => vec![plain(
            "/usr/bin/osascript",
            &[
                "-e",
                "on run argv",
                "-e",
                "display alert (item 1 of argv) message (item 2 of argv) as critical",
                "-e",
                "end run",
                title,
                message,
            ],
        )],
        "windows" => vec![AlertCommand {
            env: vec![
                ("LUMEN_ALERT_TITLE", title.to_owned()),
                ("LUMEN_ALERT_TEXT", message.to_owned()),
            ],
            ..plain(
                "powershell",
                &[
                    "-NoProfile",
                    "-Command",
                    "Add-Type -AssemblyName PresentationFramework; \
                     [System.Windows.MessageBox]::Show($env:LUMEN_ALERT_TEXT, $env:LUMEN_ALERT_TITLE)",
                ],
            )
        }],
        _ => vec![
            plain(
                "zenity",
                &[
                    "--error",
                    "--no-markup",
                    "--title",
                    title,
                    "--text",
                    message,
                ],
            ),
            plain("kdialog", &["--title", title, "--error", message]),
            plain("xmessage", &["-center", message]),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::alert_commands;

    #[test]
    fn the_message_is_never_part_of_a_script() {
        let hostile = "\" & do shell script \"x\"; $(x)";
        for os in ["macos", "windows", "linux"] {
            let commands = alert_commands(os, "Lumen", hostile);
            assert!(!commands.is_empty(), "{os}");
            for command in commands {
                assert!(
                    command
                        .args
                        .iter()
                        .all(|arg| arg == hostile || !arg.contains("$(x)")),
                    "{os}: {:?}",
                    command.args
                );
                assert!(
                    command.args.iter().any(|arg| arg == hostile)
                        || command.env.iter().any(|(_, value)| value == hostile),
                    "{os} shows the message"
                );
            }
        }
    }
}
