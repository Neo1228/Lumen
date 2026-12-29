//! What happens to a tool call that needs permission.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalMode {
    Auto,
    Ask,
    Deny,
}

impl ApprovalMode {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "on" | "allow" => Some(ApprovalMode::Auto),
            "ask" | "prompt" | "manual" => Some(ApprovalMode::Ask),
            "deny" | "off" | "block" => Some(ApprovalMode::Deny),
            _ => None,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            ApprovalMode::Auto => "auto",
            ApprovalMode::Ask => "ask",
            ApprovalMode::Deny => "deny",
        }
    }
}
