//! Keep-awake integration: prevents idle/system sleep while agents work.
//!
//! Uses the cross-platform `keepawake` crate (IOPMAssertion on macOS,
//! systemd-inhibit/logind on Linux, SetThreadExecutionState on Windows).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeepAwakeMode {
    Off,
    Busy,
    Always,
}

impl KeepAwakeMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "disable" | "disabled" => Some(KeepAwakeMode::Off),
            "busy" | "auto" | "agents" | "working" => Some(KeepAwakeMode::Busy),
            "always" | "on" | "true" | "1" => Some(KeepAwakeMode::Always),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            KeepAwakeMode::Off => "off",
            KeepAwakeMode::Busy => "busy",
            KeepAwakeMode::Always => "always",
        }
    }
}

/// Active OS sleep assertion; released when dropped.
pub struct KeepAwakeGuard {
    _inner: Option<keepawake::KeepAwake>,
}

impl std::fmt::Debug for KeepAwakeGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeepAwakeGuard")
            .field("active", &self.active())
            .finish()
    }
}

impl KeepAwakeGuard {
    pub fn acquire() -> Self {
        let created = keepawake::Builder::default()
            .display(false)
            .idle(true)
            .sleep(true)
            .reason("Lumen agent is running")
            .app_name("Lumen")
            .app_reverse_domain("dev.lumen.lumen")
            .create();
        Self {
            _inner: created.ok(),
        }
    }

    pub fn active(&self) -> bool {
        self._inner.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_awake_mode_parses_aliases() {
        assert_eq!(KeepAwakeMode::parse("off"), Some(KeepAwakeMode::Off));
        assert_eq!(KeepAwakeMode::parse("BUSY"), Some(KeepAwakeMode::Busy));
        assert_eq!(KeepAwakeMode::parse(" auto "), Some(KeepAwakeMode::Busy));
        assert_eq!(KeepAwakeMode::parse("always"), Some(KeepAwakeMode::Always));
        assert_eq!(KeepAwakeMode::parse("bogus"), None);
        assert_eq!(KeepAwakeMode::Busy.label(), "busy");
    }
}
