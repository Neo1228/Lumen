//! Managed hook installers: each agent CLI's own hook config gets a command entry pointing at
//! the Lumen hook script written in the data dir. Installs are idempotent, always merge into the
//! file as it is now, preserve foreign entries and refuse files that cannot be read or parsed. The original file bytes are kept in a
//! sidecar so an uninstall restores the file byte-for-byte when the user did not edit it.

mod codex;
mod cursor;
mod json;
mod kimi;
mod sidecar;
pub(crate) mod spec;
mod status;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value as TomlValue, value};

use crate::agents::hooks;
use crate::scripts::{agent_hooks_dir, hook_command_for, write_gate_script, write_hook_script};

use codex::*;
use cursor::*;
use json::*;
use kimi::*;
use sidecar::*;
use spec::*;
use status::*;

pub use spec::{ConfigStyle, InstallState, InstallStatus, InstallerSpec};
pub use status::{status, status_all};

/// Agent ids with a managed installer (the reference's 23).
pub const MANAGED_AGENTS: [&str; 23] = [
    "claude",
    "openclaude",
    "codex",
    "gemini",
    "qoder",
    "qoder-cn",
    "qwen-code",
    "codebuddy",
    "antigravity",
    "amp",
    "cursor",
    "droid",
    "command-code",
    "grok",
    "copilot",
    "hermes",
    "devin",
    "kimi",
    "muse",
    "zcode",
    "dsh",
    "jcode",
    "kiro",
];

/// Their ids.
pub const GATED_AGENTS: [&str; 6] = ["claude", "gemini", "droid", "qwen-code", "kimi", "copilot"];

/// The running program when it is Lumen, which the gate hook has to call.
fn lumen_program() -> Option<PathBuf> {
    program_from(
        std::env::current_exe().ok(),
        lumen_common::proc::login_env::var_os("APPIMAGE"),
        lumen_common::proc::login_env::var_os("APPDIR"),
    )
}

/// `exe` when it is Lumen; inside an AppImage the image file, because the mounted path is gone
/// after the app quits.
fn program_from(
    exe: Option<PathBuf>,
    appimage: Option<OsString>,
    appdir: Option<OsString>,
) -> Option<PathBuf> {
    let exe = exe.filter(|exe| exe.file_stem().is_some_and(|stem| stem == "lumen"))?;
    let mounted = appdir.is_some_and(|dir| !dir.is_empty() && exe.starts_with(dir));
    Some(
        appimage
            .filter(|path| mounted && !path.is_empty())
            .map_or(exe, PathBuf::from),
    )
}

/// Install the managed hook for `agent` under an explicit `home` and Lumen data dir.
pub fn install(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    install_with(agent, home, data_dir, lumen_program().as_deref())
}

/// [`install`] with the Lumen program the gate hook calls; without one only the status hook is
/// installed.
fn install_with(agent: &str, home: &Path, data_dir: &Path, lumen: Option<&Path>) -> InstallStatus {
    install_in(agent, home, data_dir, lumen, &live_env(home))
}

/// Point the gate hooks at the running Lumen again after it moved or was updated.
pub fn refresh_gates(home: &Path, data_dir: &Path) {
    refresh_gates_with(home, data_dir, lumen_program().as_deref());
}

fn refresh_gates_with(home: &Path, data_dir: &Path, lumen: Option<&Path>) {
    let Some(lumen) = lumen else {
        return;
    };
    for agent in GATED_AGENTS {
        if let Some(sidecar) = read_sidecar(data_dir, agent)
            && sidecar.get("gate_program").and_then(Value::as_str) != lumen.to_str()
        {
            install_with(agent, home, data_dir, Some(lumen));
        }
    }
}

fn install_in(
    agent: &str,
    home: &Path,
    data_dir: &Path,
    lumen: Option<&Path>,
    env: Env<'_>,
) -> InstallStatus {
    let Some(spec) = installer_spec(agent) else {
        return InstallStatus {
            agent: agent.to_owned(),
            state: InstallState::Error,
            config_path: String::new(),
            script_path: String::new(),
            detail: Some(lumen_i18n::tr_with(
                "korean.msg.unknown_agent",
                &[("agent", &agent)],
            )),
            installed_events: 0,
            total_events: 0,
        };
    };
    let config = config_path(spec, home, env);
    let script = match write_hook_script(data_dir, spec.id) {
        Ok(path) => path,
        Err(err) => return status_from_counts(spec, &config, &PathBuf::new(), 0, Some(err)),
    };
    let program = lumen.filter(|_| gate_event(spec.id).is_some());
    let gate_script = match program {
        Some(lumen) => write_gate_script(data_dir, spec.id, lumen).map(Some),
        None => Ok(None),
    };
    let gate_script = match gate_script {
        Ok(gate) => gate,
        Err(err) => return status_from_counts(spec, &config, &script, 0, Some(err)),
    };
    let gate = gate_script
        .as_deref()
        .zip(program)
        .map(|(script, program)| Gate {
            script,
            program,
            data_dir,
        });
    let result = prior(data_dir, spec.id, &config).and_then(|prior| {
        let (text, previous_notify) = match spec.style {
            ConfigStyle::ClaudeJson | ConfigStyle::GeminiJson | ConfigStyle::CopilotJson => (
                install_json(spec, &config, &script, &prior, gate.as_ref())?,
                None,
            ),
            ConfigStyle::CursorJson => (install_cursor_json(spec, &config, &script, &prior)?, None),
            ConfigStyle::CodexNotifyToml => {
                install_codex_toml(spec, &config, &script, data_dir, &prior)?
            }
            ConfigStyle::KimiToml => (
                install_kimi_toml(spec, &config, &script, &prior, gate.as_ref())?,
                None,
            ),
        };
        if prior.current.as_deref() != Some(text.as_str()) {
            write_config(&config, &text)?;
        }
        write_sidecar(
            data_dir,
            spec.id,
            &config,
            &prior,
            &text,
            previous_notify.as_deref(),
            program,
        )
    });
    match result {
        // What the config holds now; whether the program is still there is a later question.
        Ok(()) => entries_status(agent, home, data_dir, env),
        Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
    }
}

fn write_config(config: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = config.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    // A symlinked config (dotfiles) is written where it points, so it stays a link.
    let target = match std::fs::symlink_metadata(config) {
        Ok(meta) if meta.is_symlink() => {
            std::fs::canonicalize(config).map_err(|err| err.to_string())?
        }
        _ => config.to_path_buf(),
    };
    lumen_core::fsutil::write_atomic(&target, text).map_err(|err| err.to_string())
}

/// Remove the managed hook for `agent`, restoring the original file when it was not edited.
pub fn remove(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    let Some(spec) = installer_spec(agent) else {
        return InstallStatus {
            agent: agent.to_owned(),
            state: InstallState::Error,
            config_path: String::new(),
            script_path: String::new(),
            detail: Some(lumen_i18n::tr_with(
                "korean.msg.unknown_agent",
                &[("agent", &agent)],
            )),
            installed_events: 0,
            total_events: 0,
        };
    };
    let env = live_env(home);
    let script = crate::scripts::script_path(data_dir, spec.id);
    let sidecar = read_sidecar(data_dir, spec.id);
    // Take the entries out of the file they were put in, wherever the variables point now.
    let config = sidecar
        .as_ref()
        .and_then(|sidecar| sidecar.get("config_path")?.as_str().map(PathBuf::from))
        .unwrap_or_else(|| config_path(spec, home, &env));
    let current = match read_config(&config) {
        Ok(current) => current,
        Err(detail) => return status_from_counts(spec, &config, &script, 0, Some(detail)),
    };
    if let (Some(sidecar), Some(current)) = (&sidecar, &current)
        && sidecar.get("installed_text").and_then(Value::as_str) == Some(current.as_str())
    {
        let had_file = sidecar
            .get("had_file")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let original = sidecar.get("original").and_then(Value::as_str);
        let restored = match original {
            _ if !had_file => {
                let _ = std::fs::remove_file(&config);
                Some(Ok(()))
            }
            Some(original) => Some(write_config(&config, original)),
            // No clean original: strip our entries below.
            None => None,
        };
        match restored {
            Some(Ok(())) => {
                remove_sidecar(data_dir, spec.id);
                return status(agent, home, data_dir);
            }
            Some(Err(_)) => {
                return status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(lumen_i18n::tr(
                        "korean.msg.could_not_restore_original_config",
                    )),
                );
            }
            None => {}
        }
    }
    // The user or another tool edited the config after install: strip only our entries.
    let result = match spec.style {
        ConfigStyle::ClaudeJson | ConfigStyle::GeminiJson | ConfigStyle::CopilotJson => {
            strip_json(spec, &config)
        }
        ConfigStyle::CursorJson => strip_json(spec, &config),
        ConfigStyle::CodexNotifyToml => strip_codex_toml(
            spec,
            &config,
            sidecar
                .as_ref()
                .and_then(|sidecar| sidecar.get("previous_notify")?.as_str()),
        ),
        ConfigStyle::KimiToml => strip_kimi_toml(spec, &config),
    };
    match result {
        Ok(()) => {
            remove_sidecar(data_dir, spec.id);
            status(agent, home, data_dir)
        }
        Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
    }
}

pub fn install_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| install(agent, home, data_dir))
        .collect()
}

pub fn remove_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| remove(agent, home, data_dir))
        .collect()
}

/// Default home directory for live installs.
pub fn user_home() -> Option<PathBuf> {
    lumen_common::host::home_dir()
}

fn gate_event(agent: &str) -> Option<&'static str> {
    Some(hooks(agent)?.gate?.event)
}

pub fn installer_spec(agent: &str) -> Option<&'static InstallerSpec> {
    hooks(agent)?.install.as_ref()
}
