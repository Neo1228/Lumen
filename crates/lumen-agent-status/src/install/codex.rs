//! Codex's `config.toml` notify entry.

use super::*;

pub(super) fn install_codex_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    data_dir: &Path,
    prior: &Prior,
) -> Result<(String, Option<String>), String> {
    let mut doc: DocumentMut = match &prior.current {
        Some(text) => text.parse().map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => DocumentMut::new(),
    };
    let command = hook_command_for(spec.id, script, cfg!(windows));
    let mut array = toml_edit::Array::new();
    array.push(TomlValue::from(command));
    // The user's own notifier, which ours replaces while installed.
    let previous_notify = match doc.get("notify").and_then(Item::as_value) {
        Some(notify) if !is_owned_notify(notify, spec.id) => Some(notify.to_string()),
        _ => read_sidecar(data_dir, spec.id)
            .and_then(|sidecar| sidecar.get("previous_notify")?.as_str().map(str::to_owned)),
    };
    doc["notify"] = value(array);
    Ok((doc.to_string(), previous_notify))
}

pub(super) fn is_owned_notify(notify: &TomlValue, agent: &str) -> bool {
    notify.as_array().is_some_and(|array| {
        array.iter().any(|value| {
            value
                .as_str()
                .is_some_and(|text| is_owned_command(text, agent))
        })
    })
}

pub(super) fn strip_codex_toml(
    spec: &InstallerSpec,
    config: &Path,
    previous_notify: Option<&str>,
) -> Result<(), String> {
    let Some(text) = read_config(config)? else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|err| {
        lumen_i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let owned = doc
        .get("notify")
        .and_then(Item::as_value)
        .is_some_and(|notify| is_owned_notify(notify, spec.id));
    if owned {
        match previous_notify.and_then(|text| text.trim().parse::<TomlValue>().ok()) {
            Some(previous) => doc["notify"] = value(previous),
            None => {
                doc.remove("notify");
            }
        }
    }
    let text = doc.to_string();
    write_config(config, &text)
}
