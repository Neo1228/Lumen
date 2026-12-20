//! The closed event taxonomy. Each event has a fixed set of properties whose values are enums,
//! booleans, bounded counts or a version string; nothing else can be recorded. The table in
//! `docs/reference/telemetry.md` is generated from [`EVENTS`] and a test keeps them equal.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{PlatformError, Result};

/// The allowed values of one property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// One of a fixed list of strings.
    Enum(&'static [&'static str]),
    Bool,
    /// An integer from 0 to 1,000,000.
    Count,
    /// A version such as `0.2.0-beta.1` (digits, letters, `.`, `-`, `+`; at most 32 characters).
    Version,
}

/// One property of an event.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub name: &'static str,
    pub kind: PropKind,
}

/// One event in the registry.
#[derive(Clone, Copy, Debug)]
pub struct EventDef {
    pub name: &'static str,
    pub description: &'static str,
    pub props: &'static [Prop],
    /// Events of this kind accepted per minute; the rest are dropped.
    pub per_minute: u32,
}

/// Feature areas `feature_used` may name. Only these values are accepted.
pub const FEATURES: &[&str] = &[
    "settings",
    "ipc",
    "terminal",
    "editor",
    "browser",
    "search",
    "agents",
    "git",
    "plugins",
    "orchestration",
    "forge",
    "automations",
    "bots",
];
const OS: PropKind = PropKind::Enum(&["macos", "linux", "windows"]);
const ARCH: PropKind = PropKind::Enum(&["x86_64", "aarch64"]);
const CHANNEL: PropKind = PropKind::Enum(&["stable", "beta"]);

/// Every event Lumen can record. Adding one here is the only way to extend telemetry.
pub const EVENTS: &[EventDef] = &[
    EventDef {
        name: "app_opened",
        description: "The app started.",
        props: &[
            Prop {
                name: "version",
                kind: PropKind::Version,
            },
            Prop {
                name: "os",
                kind: OS,
            },
            Prop {
                name: "arch",
                kind: ARCH,
            },
        ],
        per_minute: 2,
    },
    EventDef {
        name: "feature_used",
        description: "A feature area was used at least once in this session.",
        props: &[Prop {
            name: "feature",
            kind: PropKind::Enum(FEATURES),
        }],
        per_minute: 30,
    },
    EventDef {
        name: "agent_run_finished",
        description: "An agent turn ended.",
        props: &[
            Prop {
                name: "backend",
                kind: PropKind::Enum(&["native", "cli_agent", "other"]),
            },
            Prop {
                name: "outcome",
                kind: PropKind::Enum(&["completed", "failed", "cancelled"]),
            },
        ],
        per_minute: 20,
    },
    EventDef {
        name: "update_check",
        description: "An update check finished.",
        props: &[
            Prop {
                name: "outcome",
                kind: PropKind::Enum(&["available", "up_to_date", "failed"]),
            },
            Prop {
                name: "channel",
                kind: CHANNEL,
            },
        ],
        per_minute: 5,
    },
    EventDef {
        name: "update_applied",
        description: "An update install ended.",
        props: &[
            Prop {
                name: "result",
                kind: PropKind::Enum(&["applied", "failed", "rolled_back"]),
            },
            Prop {
                name: "channel",
                kind: CHANNEL,
            },
        ],
        per_minute: 5,
    },
    EventDef {
        name: "crash_dialog",
        description: "The crash report dialog was answered.",
        props: &[Prop {
            name: "action",
            kind: PropKind::Enum(&["copied", "deleted", "sent", "issue_opened", "dismissed"]),
        }],
        per_minute: 5,
    },
    EventDef {
        name: "telemetry_opt_in",
        description: "The user turned telemetry on (opting out records nothing).",
        props: &[],
        per_minute: 2,
    },
];

/// A validated event, ready to be logged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub event: String,
    /// Seconds since the epoch, rounded down to the minute.
    pub ts: u64,
    pub props: Map<String, Value>,
}

/// Look up an event definition.
#[must_use]
pub fn definition(name: &str) -> Option<&'static EventDef> {
    EVENTS.iter().find(|def| def.name == name)
}

fn check_value(event: &str, prop: &Prop, value: &Value) -> Result<()> {
    let bad = |why: &str| PlatformError::Config(format!("telemetry {event}.{}: {why}", prop.name));
    match (prop.kind, value) {
        (PropKind::Enum(allowed), Value::String(text)) if allowed.contains(&text.as_str()) => {
            Ok(())
        }
        (PropKind::Enum(_), _) => Err(bad("value is not in the allowed list")),
        (PropKind::Bool, Value::Bool(_)) => Ok(()),
        (PropKind::Count, Value::Number(n)) if n.as_u64().is_some_and(|n| n <= 1_000_000) => Ok(()),
        (PropKind::Version, Value::String(text))
            if !text.is_empty()
                && text.len() <= 32
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')) =>
        {
            Ok(())
        }
        _ => Err(bad("wrong type or out of range")),
    }
}

/// Check `props` against the registry and build the event stamped with `now` (seconds).
pub fn validate(name: &str, props: Map<String, Value>, now: u64) -> Result<Event> {
    let def = definition(name)
        .ok_or_else(|| PlatformError::Config(format!("unknown telemetry event {name:?}")))?;
    for key in props.keys() {
        if !def.props.iter().any(|prop| prop.name == key) {
            return Err(PlatformError::Config(format!(
                "telemetry {name}: unknown property {key:?}"
            )));
        }
    }
    for prop in def.props {
        let value = props.get(prop.name).ok_or_else(|| {
            PlatformError::Config(format!(
                "telemetry {name}: missing property {:?}",
                prop.name
            ))
        })?;
        check_value(name, prop, value)?;
    }
    Ok(Event {
        event: name.to_owned(),
        ts: now - now % 60,
        props,
    })
}

/// The taxonomy as a Markdown table (the body of `docs/reference/telemetry.md`).
#[must_use]
pub fn markdown_table() -> String {
    let mut out = String::from(
        "| Event | When | Properties (allowed values) | Max per minute |\n|---|---|---|---|\n",
    );
    for def in EVENTS {
        let props = if def.props.is_empty() {
            "none".to_owned()
        } else {
            def.props
                .iter()
                .map(|prop| match prop.kind {
                    PropKind::Enum(values) => format!("`{}`: {}", prop.name, values.join(", ")),
                    PropKind::Bool => format!("`{}`: true or false", prop.name),
                    PropKind::Count => format!("`{}`: whole number 0 to 1,000,000", prop.name),
                    PropKind::Version => format!("`{}`: app version", prop.name),
                })
                .collect::<Vec<_>>()
                .join("; ")
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            def.name, def.description, props, def.per_minute
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn valid_events_pass_and_timestamps_round_to_the_minute() {
        let event = validate(
            "agent_run_finished",
            props(serde_json::json!({"backend": "native", "outcome": "completed"})),
            1_000_059,
        )
        .expect("valid");
        assert_eq!(event.ts, 1_000_020);
        assert!(validate("telemetry_opt_in", Map::new(), 5).is_ok());
    }

    #[test]
    fn the_registry_rejects_everything_outside_it() {
        let cases = [
            ("made_up", serde_json::json!({})),
            ("feature_used", serde_json::json!({})),
            (
                "feature_used",
                serde_json::json!({"feature": "terminal", "path": "/Users/x"}),
            ),
            (
                "feature_used",
                serde_json::json!({"feature": "/Users/x/secret.txt"}),
            ),
            ("feature_used", serde_json::json!({"feature": 3})),
            (
                "app_opened",
                serde_json::json!({"version": "1.0 oops", "os": "linux", "arch": "x86_64"}),
            ),
            (
                "app_opened",
                serde_json::json!({"version": "1.0", "os": "plan9", "arch": "x86_64"}),
            ),
        ];
        for (name, value) in cases {
            assert!(
                validate(name, props(value.clone()), 0).is_err(),
                "{name} {value}"
            );
        }
    }

    #[test]
    fn the_reference_doc_lists_exactly_the_registry() {
        let table = markdown_table();
        if std::env::var_os("LUMEN_PRINT_TELEMETRY_TABLE").is_some() {
            println!("{table}");
        }
        let doc = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/reference/telemetry.md"),
        )
        .expect("docs/reference/telemetry.md");
        assert!(
            doc.contains(&table),
            "docs/reference/telemetry.md is out of date; regenerate the table from markdown_table()"
        );
    }

    #[test]
    fn every_feature_area_is_accepted_and_nothing_else_is() {
        for feature in FEATURES {
            let event = validate(
                "feature_used",
                props(serde_json::json!({"feature": feature})),
                0,
            )
            .expect(feature);
            assert_eq!(event.props["feature"], *feature);
        }
        assert!(
            validate(
                "feature_used",
                props(serde_json::json!({"feature": "not_a_feature"})),
                0
            )
            .is_err()
        );
    }

    #[test]
    fn every_enum_value_is_short_and_plain() {
        for def in EVENTS {
            assert!(def.per_minute > 0);
            for prop in def.props {
                if let PropKind::Enum(values) = prop.kind {
                    assert!(
                        values.iter().all(|v| v.len() <= 16
                            && v.bytes().all(|b| b.is_ascii_lowercase()
                                || b.is_ascii_digit()
                                || b == b'_')),
                        "{}.{}",
                        def.name,
                        prop.name
                    );
                }
            }
        }
    }
}
