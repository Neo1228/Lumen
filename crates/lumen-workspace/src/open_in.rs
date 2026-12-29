//! The "Open in" registry: which apps a workspace can be opened in, which of them this computer
//! has, and how one is launched. Apps are launched without a shell: `open -a <App>` on macOS when
//! the application bundle exists, otherwise the app's terminal command with the folder appended.

use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Most apps in the Open in menu.
pub const MAX_APPS: usize = 8;
const MAX_LABEL_CHARS: usize = 40;
const MAX_COMMAND_BYTES: usize = 300;

/// One app of the user's menu: a stable id, the label shown and the terminal command that opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenInApp {
    pub id: String,
    pub label: String,
    pub command: String,
}

/// What kind of app a preset is (decides how it is launched).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Editor,
    Terminal,
    FileManager,
}

/// A known app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    /// Terminal command (empty when the app has none).
    pub command: &'static str,
    /// macOS application bundle name without `.app`.
    pub mac_app: &'static str,
    pub kind: Kind,
}

/// The presets the "Add app" menu offers.
pub const PRESETS: [Preset; 9] = [
    Preset {
        id: "vscode",
        label: "VS Code",
        command: "code",
        mac_app: "Visual Studio Code",
        kind: Kind::Editor,
    },
    Preset {
        id: "cursor",
        label: "Cursor",
        command: "cursor",
        mac_app: "Cursor",
        kind: Kind::Editor,
    },
    Preset {
        id: "zed",
        label: "Zed",
        command: "zed",
        mac_app: "Zed",
        kind: Kind::Editor,
    },
    Preset {
        id: "xcode",
        label: "Xcode",
        command: "xed",
        mac_app: "Xcode",
        kind: Kind::Editor,
    },
    Preset {
        id: "sublime",
        label: "Sublime Text",
        command: "subl",
        mac_app: "Sublime Text",
        kind: Kind::Editor,
    },
    Preset {
        id: "idea",
        label: "IntelliJ IDEA",
        command: "idea",
        mac_app: "IntelliJ IDEA",
        kind: Kind::Editor,
    },
    Preset {
        id: "terminal",
        label: "Terminal",
        command: "",
        mac_app: "Terminal",
        kind: Kind::Terminal,
    },
    Preset {
        id: "iterm",
        label: "iTerm",
        command: "",
        mac_app: "iTerm",
        kind: Kind::Terminal,
    },
    Preset {
        id: "finder",
        label: "Finder",
        command: "",
        mac_app: "Finder",
        kind: Kind::FileManager,
    },
];

/// The preset a saved app comes from (same id).
#[must_use]
pub fn preset_of(app: &OpenInApp) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == app.id)
}

/// The saved form of a preset.
#[must_use]
pub fn from_preset(preset: &Preset) -> OpenInApp {
    OpenInApp {
        id: preset.id.to_owned(),
        label: preset.label.to_owned(),
        command: preset.command.to_owned(),
    }
}

/// The default menu: the editors the file menu always offered, in its order.
#[must_use]
pub fn default_apps() -> Vec<OpenInApp> {
    ["vscode", "zed", "cursor", "xcode"]
        .iter()
        .filter_map(|id| PRESETS.iter().find(|preset| preset.id == *id))
        .map(from_preset)
        .collect()
}

/// Whether `app` can be saved: a label and either a command or a preset that needs none.
#[must_use]
pub fn complete(app: &OpenInApp) -> bool {
    let label = app.label.trim();
    if label.is_empty() {
        return false;
    }
    !app.command.trim().is_empty() || preset_of(app).is_some()
}

/// Keep complete, de-duplicated apps (first one wins), trimmed and bounded, at most [`MAX_APPS`].
#[must_use]
pub fn normalize(apps: Vec<OpenInApp>) -> Vec<OpenInApp> {
    let mut out: Vec<OpenInApp> = Vec::new();
    for mut app in apps {
        app.label = app.label.trim().chars().take(MAX_LABEL_CHARS).collect();
        app.command = app.command.trim().to_owned();
        let ok_id = !app.id.is_empty()
            && app.id.len() <= 64
            && app
                .id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
        if !ok_id
            || app.command.len() > MAX_COMMAND_BYTES
            || app.command.chars().any(char::is_control)
            || !complete(&app)
            || out.iter().any(|kept| kept.id == app.id)
        {
            continue;
        }
        out.push(app);
        if out.len() == MAX_APPS {
            break;
        }
    }
    out
}

fn bundle_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        PathBuf::from("/System/Library/CoreServices"),
    ];
    if let Some(home) = home {
        dirs.push(home.join("Applications"));
    }
    dirs
}

/// Whether an executable called `program` is on `PATH`.
#[must_use]
pub fn on_path(program: &str) -> bool {
    if program.is_empty() || program.contains(['/', '\\']) {
        return Path::new(program).is_file();
    }
    let Some(paths) = lumen_common::proc::login_env::var_os("PATH") else {
        return false;
    };
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(&paths).any(|dir| {
        exts.iter()
            .any(|ext| dir.join(format!("{program}{ext}")).is_file())
    })
}

fn mac_bundle(name: &str, home: Option<&Path>) -> bool {
    cfg!(target_os = "macos")
        && bundle_dirs(home)
            .iter()
            .any(|dir| dir.join(format!("{name}.app")).is_dir())
}

/// Whether this computer has the app: its macOS bundle or its terminal command.
#[must_use]
pub fn available(app: &OpenInApp, home: Option<&Path>) -> bool {
    if let Some(preset) = preset_of(app) {
        if preset.kind == Kind::FileManager {
            return true;
        }
        if mac_bundle(preset.mac_app, home) {
            return true;
        }
    }
    let program = app.command.split_whitespace().next().unwrap_or("");
    !program.is_empty() && on_path(program)
}

/// The presets this computer has.
#[must_use]
pub fn detect(home: Option<&Path>) -> Vec<&'static Preset> {
    PRESETS
        .iter()
        .filter(|preset| available(&from_preset(preset), home))
        .collect()
}

/// A process to start: program, arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
}

/// How to open `path` in `app`. `macos_bundle` says whether the preset's bundle exists.
/// `None` when the app has neither a bundle nor a command.
#[must_use]
pub fn launch_spec(
    app: &OpenInApp,
    path: &Path,
    macos: bool,
    macos_bundle: bool,
) -> Option<LaunchSpec> {
    let target = path.to_string_lossy().into_owned();
    let preset = preset_of(app);
    if let Some(preset) = preset {
        if preset.kind == Kind::FileManager {
            let program = if macos {
                "open"
            } else if cfg!(windows) {
                "explorer"
            } else {
                "xdg-open"
            };
            return Some(LaunchSpec {
                program: program.to_owned(),
                args: vec![target],
            });
        }
        if macos && macos_bundle {
            return Some(LaunchSpec {
                program: "open".to_owned(),
                args: vec!["-a".to_owned(), preset.mac_app.to_owned(), target],
            });
        }
    }
    let mut parts = app.command.split_whitespace();
    let program = parts.next()?.to_owned();
    let mut args: Vec<String> = parts.map(str::to_owned).collect();
    args.push(target);
    Some(LaunchSpec { program, args })
}

/// Open `path` in `app` without waiting for it.
///
/// # Errors
///
/// Returns a short reason when the app cannot be started.
pub fn launch(app: &OpenInApp, path: &Path, home: Option<&Path>) -> Result<(), String> {
    let bundle = preset_of(app).is_some_and(|preset| mac_bundle(preset.mac_app, home));
    let spec = launch_spec(app, path, cfg!(target_os = "macos"), bundle)
        .ok_or_else(|| format!("{} has no terminal command", app.label))?;
    let mut child = lumen_common::proc::command(lumen_common::host::program(&spec.program))
        .args(&spec.args)
        .current_dir(if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        })
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", app.label))?;
    // Reap the child off-thread so it never lingers as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
