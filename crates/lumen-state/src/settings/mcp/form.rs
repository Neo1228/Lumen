//! The add and edit form of one server.

use super::*;

/// The add/edit form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpForm {
    /// The server being edited; `None` adds a new one.
    pub editing: Option<String>,
}

/// Split a command line the way a shell would for quotes only: whitespace separates, `"..."` and
/// `'...'` group, a backslash escapes the next character outside single quotes.
pub fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(next @ ('"' | '\\')) => current.push(next),
                Some(next) => {
                    current.push('\\');
                    current.push(next);
                }
                None => current.push('\\'),
            },
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                started = true;
                current.push(chars.next().unwrap_or('\\'));
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => {
                started = true;
                current.push(c);
            }
        }
    }
    if quote.is_some() {
        return Err("unclosed quote".to_owned());
    }
    if started {
        words.push(current);
    }
    Ok(words)
}

/// The inverse of [`split_words`] for one word: quoted when it needs to be.
pub fn quote_word(word: &str) -> String {
    if !word.is_empty()
        && !word
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'))
    {
        return word.to_owned();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `https://user:pass@host/x` as `https://host/x`.
pub(super) fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("//") else {
        return url.to_owned();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rsplit_once('@') {
        Some((_, host)) => format!("{scheme}//{host}{}", &rest[end..]),
        None => url.to_owned(),
    }
}

pub(super) fn not_allowed(name: &str, value: &Value) -> bool {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let args: Vec<String> = value
        .get("args")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let env = value
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect();
    lumen_common::admin_policy::current()
        .check_mcp(lumen_common::admin_policy::McpLaunch {
            name,
            command: text("command").unwrap_or_default(),
            args: &args,
            url: text("url"),
            env: &env,
        })
        .is_err()
}

pub(super) fn entry_of(name: &str, value: &Value, enabled: bool) -> McpEntry {
    let obj = value.as_object();
    let url = obj.and_then(|o| o.get("url")).and_then(Value::as_str);
    match url {
        Some(url) => McpEntry {
            name: name.to_owned(),
            transport: McpTransport::Http,
            target: without_credentials(url),
            arg_count: 0,
            enabled,
            blocked: not_allowed(name, value),
        },
        None => McpEntry {
            name: name.to_owned(),
            transport: McpTransport::Stdio,
            target: obj
                .and_then(|o| o.get("command"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            arg_count: obj
                .and_then(|o| o.get("args"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            enabled,
            blocked: not_allowed(name, value),
        },
    }
}

impl State {
    /// Open the form to add a server, or to edit `name`.
    pub fn mcp_form_open(&mut self, editing: Option<&str>) {
        let mut name = String::new();
        let mut target = String::new();
        let mut args = String::new();
        let mut extra = String::new();
        if let Some(editing) = editing {
            let file = match self.mcp_read_user() {
                Ok(file) => file,
                Err(err) => return self.mcp_fail(err),
            };
            let mut found = file.section(ENABLED_KEY);
            if !found.contains_key(editing) {
                found = file.section(DISABLED_KEY);
            }
            let Some(value) = found.get(editing).and_then(Value::as_object) else {
                return self.mcp_fail(lumen_i18n::tr_args(
                    "state.msg.no_mcp_server_named_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&editing)),
                    )],
                ));
            };
            editing.clone_into(&mut name);
            if let Some(url) = value.get("url").and_then(Value::as_str) {
                url.clone_into(&mut target);
                extra = join_pairs(value.get("headers"), "=");
            } else {
                value
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .clone_into(&mut target);
                args = value
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(quote_word)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                extra = join_pairs(value.get("env"), "=");
            }
        }
        self.settings_set_text(SettingsField::McpName, &name);
        self.settings_set_text(SettingsField::McpTarget, &target);
        self.settings_set_text(SettingsField::McpArgs, &args);
        self.settings_set_text(SettingsField::McpExtra, &extra);
        self.app.settings_ui.mcp.form = Some(McpForm {
            editing: editing.map(str::to_owned),
        });
        self.app.settings_ui.mcp.form_error = None;
        self.settings_focus_field(if editing.is_some() {
            SettingsField::McpTarget
        } else {
            SettingsField::McpName
        });
    }

    pub fn mcp_form_close(&mut self) {
        self.app.settings_ui.mcp.form = None;
        self.app.settings_ui.mcp.form_error = None;
        self.settings_blur();
    }

    /// Validate the form and write the server into the user file.
    pub fn mcp_form_submit(&mut self) {
        let Some(form) = self.app.settings_ui.mcp.form.clone() else {
            return;
        };
        match self.mcp_apply_form(&form) {
            Ok(name) => {
                self.mcp_form_close();
                self.mcp_reload();
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "state.msg.mcp_server_name_saved_it_starts_when_a_tool_needs_it",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                    )],
                ));
            }
            Err(err) => {
                self.app.settings_ui.mcp.form_error = Some(lumen_i18n::error_text::localize(&err))
            }
        }
    }

    pub(super) fn mcp_apply_form(&self, form: &McpForm) -> Result<String, String> {
        let ui = &self.app.settings_ui;
        let name = ui.text(SettingsField::McpName).trim().to_owned();
        let target = ui.text(SettingsField::McpTarget).trim().to_owned();
        if name.is_empty() {
            return Err(lumen_i18n::tr("korean.msg.name_the_server"));
        }
        if target.is_empty() {
            return Err(lumen_i18n::tr("korean.msg.enter_a_command_or_an_https_url"));
        }
        let extra = split_words(ui.text(SettingsField::McpExtra)).map_err(|err| {
            lumen_i18n::tr_with("korean.msg.environment_or_headers", &[("err", &err)])
        })?;
        let pairs = |what: &str| -> Result<Map<String, Value>, String> {
            let mut map = Map::new();
            for word in &extra {
                let Some((key, value)) = word.split_once('=') else {
                    return Err(lumen_i18n::tr_with(
                        "korean.msg.write_key_value_got",
                        &[("what", &what), ("word", &word)],
                    ));
                };
                map.insert(key.to_owned(), Value::String(value.to_owned()));
            }
            Ok(map)
        };
        let entry = if target.starts_with("http://") || target.starts_with("https://") {
            let mut obj = Map::new();
            obj.insert("url".to_owned(), Value::String(target));
            let headers = pairs("Headers")?;
            if !headers.is_empty() {
                obj.insert("headers".to_owned(), Value::Object(headers));
            }
            Value::Object(obj)
        } else {
            let args = split_words(ui.text(SettingsField::McpArgs))
                .map_err(|err| format!("Arguments: {err}"))?;
            let mut obj = Map::new();
            obj.insert("command".to_owned(), Value::String(target));
            if !args.is_empty() {
                obj.insert(
                    "args".to_owned(),
                    Value::Array(args.into_iter().map(Value::String).collect()),
                );
            }
            let env = pairs("Environment")?;
            if !env.is_empty() {
                obj.insert("env".to_owned(), Value::Object(env));
            }
            Value::Object(obj)
        };
        let mut file = self.mcp_read_user()?;
        let mut enabled = file.section(ENABLED_KEY);
        let mut disabled = file.section(DISABLED_KEY);
        let entry = match form.editing.as_deref() {
            Some(old) => keep_unowned_keys(enabled.get(old).or_else(|| disabled.get(old)), entry),
            None => entry,
        };
        // The loader's own validation decides what is acceptable (transport policy, sizes).
        let mut probe = Map::new();
        probe.insert(name.clone(), entry.clone());
        let mut wrapper = Map::new();
        wrapper.insert(ENABLED_KEY.to_owned(), Value::Object(probe));
        let parsed = lumen_provider::parse_mcp_config(&Value::Object(wrapper).to_string());
        if parsed.servers.len() != 1 {
            return Err(parsed.warnings.first().cloned().unwrap_or_else(|| {
                lumen_i18n::tr("korean.msg.the_server_definition_was_not_accepted")
            }));
        }
        let renamed = form.editing.as_deref().is_some_and(|old| old != name);
        let was_disabled = form
            .editing
            .as_deref()
            .is_some_and(|old| disabled.contains_key(old));
        if (form.editing.is_none() || renamed)
            && (enabled.contains_key(&name) || disabled.contains_key(&name))
        {
            return Err(lumen_i18n::tr_with(
                "korean.msg.a_server_named_already_exists",
                &[("name", &name)],
            ));
        }
        if let Some(old) = form.editing.as_deref() {
            enabled.remove(old);
            disabled.remove(old);
        }
        if was_disabled {
            disabled.insert(name.clone(), entry);
        } else {
            if enabled.len() >= MAX_SERVERS {
                return Err(lumen_i18n::tr_with(
                    "korean.msg.at_most_servers_are_loaded",
                    &[("MAX_SERVERS", &MAX_SERVERS)],
                ));
            }
            enabled.insert(name.clone(), entry);
        }
        file.set_section(ENABLED_KEY, enabled);
        file.set_section(DISABLED_KEY, disabled);
        self.mcp_write_user(&file)?;
        Ok(name)
    }
}

pub(super) fn join_pairs(value: Option<&Value>, sep: &str) -> String {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| {
                    value
                        .as_str()
                        .map(|value| quote_word(&format!("{key}{sep}{value}")))
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}
