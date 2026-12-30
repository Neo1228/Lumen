//! What a finished hook command said.

use serde_json::Value;

use super::Gate;
use crate::hooks::HookOutcome;

/// Lines of a failed check handed to the model: errors usually sit at the end.
pub(super) const REPORT_LINES: usize = 40;

/// The end of what a command printed.
pub(super) fn tail(lines: &[String], outcome: &HookOutcome) -> String {
    let start = lines.len().saturating_sub(REPORT_LINES);
    let text = lines.get(start..).unwrap_or_default().join("\n");
    if text.trim().is_empty() {
        format!("{}{}", outcome.stdout, outcome.stderr)
            .trim()
            .to_owned()
    } else {
        text.trim().to_owned()
    }
}

/// The JSON decision a hook printed.
pub(super) enum Decision {
    /// No decision: the exit status speaks.
    None,
    Said {
        word: String,
        reason: String,
    },
    /// It looks like JSON and is not.
    Unreadable,
}

pub(super) fn decision(stdout: &str) -> Decision {
    let text = stdout.trim_start_matches('\u{feff}').trim();
    if text.starts_with('{')
        && let Ok(value) = serde_json::from_str::<Value>(text)
    {
        return said(&value);
    }
    // Other output came first (a shell profile, a log line): every object that starts a line
    // counts, and the most restrictive one wins.
    let mut found: Option<(u8, Decision)> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let lead = line.trim_start_matches([' ', '\t', '\u{feff}']);
        if !lead.starts_with('{') {
            continue;
        }
        let rest = text
            .get(start + line.len() - lead.len()..)
            .unwrap_or_default();
        let Some(Ok(value)) = serde_json::Deserializer::from_str(rest)
            .into_iter::<Value>()
            .next()
        else {
            continue;
        };
        let next = said(&value);
        let rank = match &next {
            Decision::None => continue,
            Decision::Said { word, .. } => match word.as_str() {
                "allow" | "approve" => 0,
                "ask" => 1,
                _ => 2,
            },
            Decision::Unreadable => 3,
        };
        if found.as_ref().is_none_or(|(known, _)| rank > *known) {
            found = Some((rank, next));
        }
    }
    match found {
        Some((_, decision)) => decision,
        None if text.starts_with('{')
            || text.contains("\"decision\"")
            || text.contains("permissionDecision") =>
        {
            Decision::Unreadable
        }
        None => Decision::None,
    }
}

/// The decision one JSON object carries.
fn said(value: &Value) -> Decision {
    let specific = value.get("hookSpecificOutput");
    let field = |key: &str, nested: &str| {
        value
            .get(key)
            .or_else(|| specific.and_then(|inner| inner.get(nested)))
    };
    let Some(word) = field("decision", "permissionDecision") else {
        return Decision::None;
    };
    let reason = field("reason", "permissionDecisionReason")
        .and_then(Value::as_str)
        .unwrap_or_default();
    word.as_str()
        .map_or(Decision::Unreadable, |word| Decision::Said {
            word: word.to_owned(),
            reason: reason.to_owned(),
        })
}

/// How a blocking command went wrong, or `None` when it exited zero.
pub(super) fn failure(gate: &Gate, outcome: &HookOutcome) -> Option<String> {
    let command = &gate.command;
    if outcome.timed_out {
        Some(format!(
            "hook `{command}` timed out after {} s",
            gate.timeout.as_secs()
        ))
    } else if outcome.ok {
        None
    } else {
        Some(match outcome.exit_code {
            Some(code) => format!("hook `{command}` failed with exit code {code}"),
            None => format!("hook `{command}` did not run to the end"),
        })
    }
}
