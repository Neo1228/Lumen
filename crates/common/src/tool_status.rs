use serde::{Deserialize, Serialize};

/// Typed view of the wire status string of a tool call (`ToolNote::status` in `lumen-core`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolStatus {
    Running,
    Done,
    Error,
    Denied,
    /// A status this build does not know; shown and saved verbatim through the string field.
    #[serde(other)]
    Other,
}

impl ToolStatus {
    /// Parse a wire string; anything unknown becomes [`ToolStatus::Other`].
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw {
            "running" => Self::Running,
            "done" => Self::Done,
            "error" => Self::Error,
            "denied" => Self::Denied,
            _ => Self::Other,
        }
    }

    /// The wire string; `None` for [`ToolStatus::Other`].
    #[must_use]
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Running => Some("running"),
            Self::Done => Some("done"),
            Self::Error => Some("error"),
            Self::Denied => Some("denied"),
            Self::Other => None,
        }
    }
}

impl std::fmt::Display for ToolStatus {
    /// The wire string; an unknown status reads `unknown`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str().unwrap_or("unknown"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_status_parses_wire_strings_and_keeps_unknown_ones() {
        for (raw, status) in [
            ("running", ToolStatus::Running),
            ("done", ToolStatus::Done),
            ("error", ToolStatus::Error),
            ("denied", ToolStatus::Denied),
            ("weird", ToolStatus::Other),
        ] {
            assert_eq!(ToolStatus::parse(raw), status);
            if let Some(wire) = status.as_str() {
                assert_eq!(wire, raw);
            }
        }
    }

    #[test]
    fn serde_uses_the_lowercase_wire_strings_and_maps_unknown_to_other() {
        for status in [
            ToolStatus::Running,
            ToolStatus::Done,
            ToolStatus::Error,
            ToolStatus::Denied,
        ] {
            let wire = serde_json::to_string(&status).unwrap_or_default();
            assert_eq!(wire, format!("\"{status}\""));
            assert_eq!(serde_json::from_str::<ToolStatus>(&wire).ok(), Some(status));
        }
        assert_eq!(
            serde_json::from_str::<ToolStatus>("\"weird\"").ok(),
            Some(ToolStatus::Other)
        );
    }
}
