//! Kimi's `config.toml` hook tables.

use super::*;

pub(super) fn install_kimi_toml(
    spec: &InstallerSpec,
    config: &Path,
    script: &Path,
    prior: &Prior,
    gate: Option<&Gate<'_>>,
) -> Result<String, String> {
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
    let hooks = doc
        .entry("hooks")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    let Some(tables) = hooks.as_array_of_tables_mut() else {
        return Err(lumen_i18n::tr_with(
            "korean.msg.could_not_parse_hooks_must_be_hooks_tabl",
            &[("config", &config.display())],
        ));
    };
    tables.retain(|table| !owned_table(table, spec.id));
    for event in spec.events {
        let mut table = Table::new();
        table["event"] = value(*event);
        table["command"] = value(command.clone());
        table["timeout"] = value(5_i64);
        tables.push(table);
        if let Some(gate) = gate.filter(|_| gate_event(spec.id) == Some(*event)) {
            let mut table = Table::new();
            table["event"] = value(*event);
            table["command"] = value(hook_command_for(spec.id, gate.script, cfg!(windows)));
            table["timeout"] = value(GATE_TIMEOUT_SECONDS);
            tables.push(table);
        }
    }
    Ok(doc.to_string())
}

pub(super) fn owned_table(table: &Table, agent: &str) -> bool {
    table
        .get("command")
        .and_then(Item::as_str)
        .is_some_and(|text| is_owned_command(text, agent))
}

pub(super) fn strip_kimi_toml(spec: &InstallerSpec, config: &Path) -> Result<(), String> {
    let Some(text) = read_config(config)? else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|err| {
        lumen_i18n::tr_with(
            "korean.msg.could_not_parse",
            &[("config", &config.display()), ("err", &err)],
        )
    })?;
    let mut remove_hooks = false;
    if let Some(tables) = doc.get_mut("hooks").and_then(Item::as_array_of_tables_mut) {
        tables.retain(|table| !owned_table(table, spec.id));
        remove_hooks = tables.is_empty();
    }
    if remove_hooks {
        doc.remove("hooks");
    }
    let text = doc.to_string();
    write_config(config, &text)
}
