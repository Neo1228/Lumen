//! Whether a configured model is still served, so a host can say so before it sends anything.

use crate::config::{DEFAULT_ANTHROPIC_BASE, direct_api_base};

/// A model its vendor has retired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retirement {
    /// `YYYY-MM-DD`.
    pub date: &'static str,
    pub replacement: &'static str,
}

/// The retirement of `provider`/`model`, when the request would go to the vendor that retired it.
/// Behind another base URL the model may still be served, so nothing is said there. Reads the
/// provider configuration.
#[must_use]
pub fn retired_model(provider: &str, model: &str) -> Option<Retirement> {
    if provider != "anthropic" {
        return None;
    }
    let (date, replacement) = crate::model_table::retired_claude(model)?;
    (direct_api_base(provider) == DEFAULT_ANTHROPIC_BASE)
        .then_some(Retirement { date, replacement })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_retired_model_of_its_own_vendor_is_named() {
        let retired = retired_model("anthropic", "claude-opus-4-1");
        assert_eq!(retired.map(|r| r.replacement), Some("claude-opus-4-8"));
        assert_eq!(retired_model("anthropic", "claude-opus-4-6"), None);
        // The same id through another provider is that provider's business.
        assert_eq!(retired_model("opengateway", "claude-opus-4-1"), None);
    }
}
