//! What is installed now, per agent.

use super::*;

pub(super) fn json_status(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
) -> Result<(usize, Value), String> {
    let Some(text) = read_config(config)? else {
        return Ok((0, json!({})));
    };
    let value: Value = serde_json::from_str(&text).map_err(|err| {
        lumen_i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let command = hook_command_for(spec.id, script, cfg!(windows));
    let installed = spec
        .events
        .iter()
        .filter(|event| {
            value
                .get("hooks")
                .and_then(|hooks| hooks.get(**event))
                .and_then(Value::as_array)
                .is_some_and(|definitions| {
                    definitions
                        .iter()
                        .any(|definition| owned_command_present(definition, &command, spec.id))
                })
        })
        .count();
    Ok((installed, value))
}

pub(super) fn status_from_counts(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    installed: usize,
    detail: Option<String>,
) -> InstallStatus {
    let total = spec.events.len();
    let state = if detail.is_some() && installed == 0 {
        InstallState::Error
    } else if installed == total {
        InstallState::Installed
    } else if installed == 0 {
        InstallState::NotInstalled
    } else {
        InstallState::Partial
    };
    InstallStatus {
        agent: spec.id.to_owned(),
        state,
        config_path: config.to_string_lossy().into_owned(),
        script_path: script.to_string_lossy().into_owned(),
        detail,
        installed_events: installed,
        total_events: total,
    }
}

/// Report the current install state for `agent`.
pub fn status(agent: &str, home: &Path, data_dir: &Path) -> InstallStatus {
    status_in(agent, home, data_dir, &live_env(home))
}

/// [`status`], and a gate whose program is gone counts as partly installed.
pub(super) fn status_in(agent: &str, home: &Path, data_dir: &Path, env: Env<'_>) -> InstallStatus {
    let mut status = entries_status(agent, home, data_dir, env);
    let missing = read_sidecar(data_dir, agent)
        .and_then(|sidecar| sidecar.get("gate_program")?.as_str().map(PathBuf::from))
        .filter(|program| !program.exists());
    if status.state == InstallState::Installed
        && let Some(program) = missing
    {
        status.state = InstallState::Partial;
        status.detail = Some(format!(
            "{}: {}",
            program.display(),
            lumen_i18n::tr("korean.msg.not_found")
        ));
    }
    status
}

pub(super) fn entries_status(
    agent: &str,
    home: &Path,
    data_dir: &Path,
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
    let script = crate::scripts::script_path(data_dir, spec.id);
    match spec.style {
        ConfigStyle::ClaudeJson
        | ConfigStyle::GeminiJson
        | ConfigStyle::CopilotJson
        | ConfigStyle::CursorJson => match json_status(spec, &config, &script) {
            Ok((installed, _)) => status_from_counts(spec, &config, &script, installed, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
        ConfigStyle::CodexNotifyToml => match read_config(&config) {
            Ok(Some(text)) => match text.parse::<DocumentMut>() {
                Ok(doc) => {
                    let installed: usize = doc
                        .get("notify")
                        .and_then(Item::as_value)
                        .and_then(TomlValue::as_array)
                        .map_or(0, |array| {
                            array
                                .iter()
                                .filter(|value| {
                                    value
                                        .as_str()
                                        .is_some_and(|text| is_owned_command(text, spec.id))
                                })
                                .count()
                        });
                    status_from_counts(spec, &config, &script, usize::from(installed > 0), None)
                }
                Err(_) => status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(lumen_i18n::tr_with(
                        "korean.msg.could_not_parse_2",
                        &[("config", &config.display())],
                    )),
                ),
            },
            Ok(None) => status_from_counts(spec, &config, &script, 0, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
        ConfigStyle::KimiToml => match read_config(&config) {
            Ok(Some(text)) => match text.parse::<DocumentMut>() {
                Ok(doc) => {
                    let mut installed = 0usize;
                    let mut seen: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    if let Some(tables) = doc.get("hooks").and_then(Item::as_array_of_tables) {
                        for table in tables.iter() {
                            let owned = table
                                .get("command")
                                .and_then(Item::as_str)
                                .is_some_and(|text| is_owned_command(text, spec.id));
                            if let Some(event) = table.get("event").and_then(Item::as_str)
                                && owned
                                && seen.insert(event.to_owned())
                            {
                                installed += 1;
                            }
                        }
                    }
                    status_from_counts(spec, &config, &script, installed, None)
                }
                Err(_) => status_from_counts(
                    spec,
                    &config,
                    &script,
                    0,
                    Some(lumen_i18n::tr_with(
                        "korean.msg.could_not_parse_2",
                        &[("config", &config.display())],
                    )),
                ),
            },
            Ok(None) => status_from_counts(spec, &config, &script, 0, None),
            Err(detail) => status_from_counts(spec, &config, &script, 0, Some(detail)),
        },
    }
}

pub fn status_all(home: &Path, data_dir: &Path) -> Vec<InstallStatus> {
    MANAGED_AGENTS
        .iter()
        .map(|agent| status(agent, home, data_dir))
        .collect()
}
