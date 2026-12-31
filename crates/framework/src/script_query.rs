//! How a `--script` event names its target (`key`, or `role` and `label`) and what `expect` checks.

use lumen_ui::{HitTarget, Runtime};
use serde_json::Value;

use crate::ScriptError;

fn text<'a>(event: &'a Value, name: &str) -> Option<&'a str> {
    event.get(name).and_then(Value::as_str)
}

/// Whether `hit` has every `key`, `role`, `label` and `checked` the event names.
fn matches(hit: &HitTarget, event: &Value) -> bool {
    let same =
        |name: &str, have: Option<&str>| text(event, name).is_none_or(|want| have == Some(want));
    same("key", hit.key.as_deref())
        && same("role", hit.role.as_deref())
        && same("label", hit.label.as_deref())
        && event
            .get("checked")
            .and_then(Value::as_bool)
            .is_none_or(|want| hit.checked == Some(want))
}

fn query(event: &Value) -> String {
    ["key", "role", "label", "checked"]
        .iter()
        .filter_map(|name| event.get(*name).map(|value| format!("{name}={value}")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The key of the element an event acts on. `role` and `label` must single one out.
pub(crate) fn target_key<S: 'static>(
    runtime: &Runtime<S>,
    event: &Value,
    kind: &'static str,
) -> Result<String, ScriptError> {
    if let Some(key) = text(event, "key") {
        return Ok(key.to_owned());
    }
    if text(event, "role").is_none() && text(event, "label").is_none() {
        return Err(ScriptError::MissingField {
            event: kind,
            needs: "a key, or a role and label",
        });
    }
    let mut keys: Vec<&str> = runtime
        .scene()
        .hits
        .iter()
        .filter(|hit| matches(hit, event))
        .filter_map(|hit| hit.key.as_deref())
        .collect();
    keys.sort_unstable();
    keys.dedup();
    match keys.as_slice() {
        [key] => Ok((*key).to_owned()),
        [] => Err(ScriptError::KeyNotFound(query(event))),
        _ => Err(ScriptError::Ambiguous {
            query: query(event),
            keys: keys.join(", "),
        }),
    }
}

/// `expect`: some element matches, or with `"absent": true` none does.
pub(crate) fn expect<S: 'static>(runtime: &Runtime<S>, event: &Value) -> Result<(), ScriptError> {
    if ["key", "role", "label"]
        .iter()
        .all(|name| text(event, name).is_none())
    {
        return Err(ScriptError::MissingField {
            event: "expect",
            needs: "a key, role or label",
        });
    }
    let absent = event.get("absent").and_then(Value::as_bool) == Some(true);
    let found = runtime.scene().hits.iter().any(|hit| matches(hit, event));
    if found == absent {
        let what = if absent { "found" } else { "nothing matches" };
        return Err(ScriptError::ExpectationFailed(format!(
            "{what}: {}",
            query(event)
        )));
    }
    Ok(())
}
