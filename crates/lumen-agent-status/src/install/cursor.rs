//! Cursor's `hooks.json`.

use super::*;

pub(super) fn install_cursor_json(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
) -> Result<String, String> {
    let mut root: Value = match &prior.current {
        Some(text) => serde_json::from_str(text).map_err(|err| {
            lumen_i18n::tr_with(
                "korean.msg.could_not_parse",
                &[("config", &config.display()), ("err", &err)],
            )
        })?,
        None => json!({"version": 1}),
    };
    let Some(root_object) = root.as_object_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_not_a_json_object",
            &[("config", &config.display())],
        ));
    };
    root_object
        .entry("version".to_owned())
        .or_insert_with(|| json!(1));
    let hooks = root_object
        .entry("hooks".to_owned())
        .or_insert_with(|| json!({}));
    let Some(hooks_object) = hooks.as_object_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_hooks_is_not_an_object",
            &[("config", &config.display())],
        ));
    };
    let command = hook_command_for(spec.id, script, cfg!(windows));
    for event in spec.events {
        let entry = hooks_object
            .entry((*event).to_owned())
            .or_insert_with(|| json!([]));
        if !entry.is_array() {
            return Err(lumen_i18n::tr_with(
                "korean.msg.could_not_parse_hooks_is_not_an_array",
                &[("config", &config.display()), ("event", &event)],
            ));
        }
        let Some(definitions) = entry.as_array_mut() else {
            continue;
        };
        retain_foreign(definitions, spec.id);
        definitions.push(json!({"command": command}));
    }
    Ok(format!(
        "{}\n",
        serde_json::to_string_pretty(&root).map_err(|err| err.to_string())?
    ))
}
