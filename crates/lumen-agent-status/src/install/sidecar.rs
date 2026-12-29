//! The sidecar that keeps the user's original config bytes so an uninstall restores them.

use super::*;

/// The text of the config; `None` only when there is no file. Anything else that keeps it from
/// being read refuses, so it is never taken for an empty one.
pub(super) fn read_config(config: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(config) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )),
    }
}

pub(super) fn sidecar_path(data_dir: &Path, agent: &str) -> PathBuf {
    agent_hooks_dir(data_dir)
        .join("install-state")
        .join(format!("{agent}.json"))
}

pub(super) fn read_sidecar(data_dir: &Path, agent: &str) -> Option<Value> {
    let text = std::fs::read_to_string(sidecar_path(data_dir, agent)).ok()?;
    serde_json::from_str(&text).ok()
}

pub(super) fn write_sidecar(
    data_dir: &Path,
    agent: &str,
    config: &Path,
    prior: &Prior,
    installed_text: &str,
    previous_notify: Option<&str>,
    gate_program: Option<&Path>,
) -> Result<(), String> {
    let path = sidecar_path(data_dir, agent);
    let parent = path
        .parent()
        .ok_or_else(|| lumen_i18n::tr("korean.msg.sidecar_path_has_no_parent"))?;
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    let original = prior
        .original
        .as_deref()
        .filter(|text| !is_owned_command(text, agent));
    // The user's file as it was before Lumen's entries, kept beside the sidecar.
    if let Some(original) = original {
        lumen_core::fsutil::write_private(&parent.join(format!("{agent}.backup")), original)
            .map_err(|err| err.to_string())?;
    }
    let value = json!({
        "config_path": config.to_string_lossy(),
        "gate_program": gate_program.map(|path| path.to_string_lossy()),
        "had_file": prior.had_file,
        "original": original,
        "previous_notify": previous_notify,
        "installed_text": installed_text,
    });
    let text = serde_json::to_string_pretty(&value).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&path, text).map_err(|err| err.to_string())
}

pub(super) fn remove_sidecar(data_dir: &Path, agent: &str) {
    let _ = std::fs::remove_file(sidecar_path(data_dir, agent));
}

/// The config as it is now, and what an uninstall may put back.
pub(super) struct Prior {
    pub(super) current: Option<String>,
    pub(super) had_file: bool,
    /// The bytes to restore; `None` when uninstalling has to strip our entries instead.
    pub(super) original: Option<String>,
}

/// Every install merges into the current file. The earlier sidecar's original is carried forward
/// only while the file is exactly what that install wrote: after an edit, restoring it would
/// throw the edit away.
pub(super) fn prior(data_dir: &Path, agent: &str, config: &Path) -> Result<Prior, String> {
    let current = read_config(config)?;
    if let Some(sidecar) = read_sidecar(data_dir, agent)
        && current.is_some()
        && sidecar.get("installed_text").and_then(Value::as_str) == current.as_deref()
    {
        return Ok(Prior {
            had_file: sidecar
                .get("had_file")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            original: sidecar
                .get("original")
                .and_then(Value::as_str)
                .map(str::to_owned),
            current,
        });
    }
    Ok(Prior {
        had_file: current.is_some(),
        original: current
            .clone()
            .filter(|text| !is_owned_command(text, agent)),
        current,
    })
}
