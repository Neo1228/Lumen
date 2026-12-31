//! Session config options (`configOptions`) a turn reads and sets, and the sign-in check made
//! before a session is opened.

use serde_json::{Value, json};

use super::{AgentCaps, CallErr, Turn, truncate_chars};
use crate::config::ERROR_TEXT_CHARS;
use crate::discovery::{self, CliModel};
use crate::types::ProviderError;

/// What a `configOptions` list says about models and speed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Offered {
    pub(super) models: Vec<CliModel>,
    /// The agent has a speed option; `true` when its faster setting is on.
    pub(super) speed: Option<bool>,
}

/// The first option of `category` whose type this client knows.
fn option<'a>(options: &'a Value, category: &str) -> Option<&'a Value> {
    options.as_array()?.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some(category)
            && matches!(
                option.get("type").and_then(Value::as_str),
                Some("select" | "boolean")
            )
    })
}

/// The `(value, name)` choices of a select, flat or grouped.
fn choices<'a>(option: &'a Value) -> Vec<(&'a str, &'a str)> {
    let entries = |list: &'a Value| list.get("options").and_then(Value::as_array);
    entries(option)
        .into_iter()
        .flatten()
        .flat_map(
            |entry| match entry.get("options").and_then(Value::as_array) {
                Some(group) => group.iter().collect(),
                None => vec![entry],
            },
        )
        .filter_map(|choice| {
            let value = choice.get("value")?.as_str()?;
            let name = choice.get("name").and_then(Value::as_str).unwrap_or(value);
            Some((value, name))
        })
        .collect()
}

fn current(option: &Value) -> Option<&str> {
    option.get("currentValue").and_then(Value::as_str)
}

/// Whether the speed option is at its faster setting. A select lists its values from slowest to
/// fastest, so one with a single value is no switch.
fn speed_on(option: &Value) -> Option<bool> {
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return option.get("currentValue").and_then(Value::as_bool);
    }
    let values = choices(option);
    let fastest = values.last().filter(|_| values.len() > 1)?.0;
    Some(current(option) == Some(fastest))
}

pub(super) fn offered(options: &Value) -> Offered {
    let models = option(options, "model")
        .map(choices)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, _)| discovery::is_model_id(id))
        .map(|(id, label)| CliModel {
            id: id.to_owned(),
            label: truncate_chars(label, 80),
            efforts: Vec::new(),
        })
        .collect();
    Offered {
        models,
        speed: option(options, "speed").and_then(speed_on),
    }
}

/// The request fields that move the speed option to `fast`, when it is not there already.
fn speed_change(options: &Value, fast: bool) -> Option<Value> {
    let option = option(options, "speed")?;
    if speed_on(option)? == fast {
        return None;
    }
    let id = option.get("id")?.as_str()?;
    if option.get("type").and_then(Value::as_str) == Some("boolean") {
        return Some(json!({"configId": id, "type": "boolean", "value": fast}));
    }
    let values = choices(option);
    let value = if fast { values.last() } else { values.first() }?.0;
    Some(json!({"configId": id, "value": value}))
}

impl Turn<'_> {
    /// Ask an agent that reports its sign-in state before a session is opened, so a missing
    /// login is said before the prompt fails.
    pub(super) fn require_sign_in(&mut self, caps: &AgentCaps) -> Result<(), ProviderError> {
        if !caps.auth_status {
            return Ok(());
        }
        let status = match self.call("auth/status", json!({})) {
            Ok(status) => status,
            Err(CallErr::Fatal(err)) => return Err(err),
            Err(CallErr::Rpc(_)) => return Ok(()),
        };
        if status.get("state").and_then(Value::as_str) != Some("unauthenticated") {
            return Ok(());
        }
        let refused = ProviderError::Api(format!(
            "{} needs you to sign in first: sign in with its own command-line tool",
            self.label
        ));
        let Some(method) = self.quirks.auth.pick(&caps.auth_methods, self.env_set) else {
            return Err(refused);
        };
        match self.call("authenticate", json!({"methodId": method})) {
            Ok(_) => Ok(()),
            Err(CallErr::Fatal(err)) => Err(err),
            Err(CallErr::Rpc(_)) => Err(refused),
        }
    }

    /// Set the chosen model through its config option. `false` when the agent offers none, so
    /// the caller falls back to `session/set_model`.
    pub(super) fn apply_model_option(
        &mut self,
        session_id: &str,
        model: &str,
    ) -> Result<bool, ProviderError> {
        let Some(option) = option(&self.config, "model") else {
            return Ok(false);
        };
        let offers = choices(option).iter().any(|(value, _)| *value == model);
        if !offers {
            return Ok(false);
        }
        if current(option) != Some(model)
            && let Some(id) = option.get("id").and_then(Value::as_str)
        {
            let params = json!({"sessionId": session_id, "configId": id, "value": model});
            self.set_option(params)?;
        }
        Ok(true)
    }

    /// Move the agent's speed option to what the user chose for this agent, if they did.
    pub(super) fn apply_speed_option(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some(fast) = discovery::chosen_speed(&self.request.provider) else {
            return Ok(());
        };
        let Some(mut params) = speed_change(&self.config, fast) else {
            return Ok(());
        };
        params["sessionId"] = json!(session_id);
        self.set_option(params)
    }

    /// `session/set_config_option`, keeping the options the reply lists. A refusal is said and
    /// the turn goes on with the agent's own value.
    fn set_option(&mut self, params: Value) -> Result<(), ProviderError> {
        match self.call("session/set_config_option", params) {
            Ok(mut reply) => {
                if reply.get("configOptions").is_some_and(Value::is_array) {
                    self.config = reply["configOptions"].take();
                }
                Ok(())
            }
            Err(CallErr::Rpc(err)) => {
                let note = format!(
                    "{} refused a session option: {}",
                    self.label,
                    truncate_chars(&err.message, ERROR_TEXT_CHARS)
                );
                self.emit(crate::types::ChatEvent::Status(note));
                Ok(())
            }
            Err(CallErr::Fatal(err)) => Err(err),
        }
    }
}

#[cfg(test)]
#[path = "config_options_tests.rs"]
mod tests;
