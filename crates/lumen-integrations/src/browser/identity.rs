//! Browser identity: the user agent a live page presents (Settings > Browser > Browser identity).
//!
//! `Emulation.setUserAgentOverride` carries the string and, for `Clean`, reduced client hints so
//! `navigator.userAgentData` agrees with the header.

use serde_json::{Value, json};

use crate::error::IntegrationsError;

/// Longest custom user agent accepted, in bytes.
pub const MAX_CUSTOM_USER_AGENT: usize = 512;

/// Which identity pages see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UserAgentMode {
    /// The browser's own user agent and client hints.
    #[default]
    Native,
    /// The reduced Chrome user agent: version trimmed to its major, platform detail generic,
    /// no architecture, model or full-version client hints.
    Clean,
    /// A fixed user agent string.
    Custom(String),
}

/// What to send with `Emulation.setUserAgentOverride`.
#[derive(Clone, Debug, PartialEq)]
pub struct UserAgentOverride {
    pub user_agent: String,
    /// `userAgentMetadata`, when the override also replaces the client hints.
    pub metadata: Option<Value>,
}

impl UserAgentOverride {
    /// CDP parameters of the override.
    #[must_use]
    pub fn params(&self) -> Value {
        let mut params = json!({"userAgent": self.user_agent});
        if let Some(metadata) = &self.metadata {
            params["userAgentMetadata"] = metadata.clone();
        }
        params
    }
}

impl UserAgentMode {
    /// The override for this mode given the browser's own `original` user agent; `None` means
    /// leave the browser's identity alone.
    #[must_use]
    pub fn override_for(&self, original: &str) -> Option<UserAgentOverride> {
        match self {
            Self::Native => None,
            Self::Clean => clean_user_agent(original),
            Self::Custom(text) => {
                let text = text.trim();
                (!text.is_empty()).then(|| UserAgentOverride {
                    user_agent: text.to_owned(),
                    metadata: None,
                })
            }
        }
    }
}

/// A custom user agent as typed: trimmed, one line, no control characters.
pub fn validate_custom_user_agent(text: &str) -> Result<String, IntegrationsError> {
    let text = text.trim();
    if text.is_empty() {
        return Err("user agent is empty".to_owned().into());
    }
    if text.len() > MAX_CUSTOM_USER_AGENT {
        return Err(format!("user agent is longer than {MAX_CUSTOM_USER_AGENT} bytes").into());
    }
    if text.chars().any(char::is_control) {
        return Err("user agent contains control characters".to_owned().into());
    }
    Ok(text.to_owned())
}

/// The major version after `Chrome/` (also inside `HeadlessChrome/`).
fn chrome_major(user_agent: &str) -> Option<u32> {
    let at = user_agent.find("Chrome/")? + "Chrome/".len();
    let digits: String = user_agent[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// `(UA platform token, client-hint platform name)` of the original user agent.
fn platform_of(user_agent: &str) -> (&'static str, &'static str) {
    if user_agent.contains("Android") {
        ("Linux; Android 10; K", "Android")
    } else if user_agent.contains("Macintosh") || user_agent.contains("Mac OS X") {
        ("Macintosh; Intel Mac OS X 10_15_7", "macOS")
    } else if user_agent.contains("Windows") {
        ("Windows NT 10.0; Win64; x64", "Windows")
    } else {
        ("X11; Linux x86_64", "Linux")
    }
}

/// The reduced identity of a Chrome user agent; `None` for a browser that is not Chrome-based.
#[must_use]
pub fn clean_user_agent(original: &str) -> Option<UserAgentOverride> {
    let major = chrome_major(original)?;
    let (token, platform) = platform_of(original);
    let mobile = platform == "Android";
    let user_agent = format!(
        "Mozilla/5.0 ({token}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 {}Safari/537.36",
        if mobile { "Mobile " } else { "" }
    );
    let brands = json!([
        {"brand": "Chromium", "version": major.to_string()},
        {"brand": "Not-A.Brand", "version": "24"},
    ]);
    let metadata = json!({
        "brands": brands,
        "fullVersionList": [
            {"brand": "Chromium", "version": format!("{major}.0.0.0")},
            {"brand": "Not-A.Brand", "version": "24.0.0.0"},
        ],
        "platform": platform,
        "platformVersion": "",
        "architecture": "",
        "model": "",
        "mobile": mobile,
    });
    Some(UserAgentOverride {
        user_agent,
        metadata: Some(metadata),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.6367.119 Safari/537.36";
    const HEADLESS: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/126.0.6478.55 Safari/537.36";

    #[test]
    fn native_leaves_the_identity_alone() {
        assert_eq!(UserAgentMode::Native.override_for(MAC), None);
    }

    #[test]
    fn clean_trims_version_and_hints() {
        let over = UserAgentMode::Clean.override_for(MAC).expect("override");
        assert_eq!(
            over.user_agent,
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"
        );
        let meta = over.metadata.as_ref().expect("metadata");
        assert_eq!(meta["platform"], "macOS");
        assert_eq!(meta["architecture"], "");
        assert_eq!(meta["brands"][0]["version"], "124");
        assert!(over.params().get("userAgentMetadata").is_some());
    }

    #[test]
    fn clean_drops_the_headless_marker() {
        let over = clean_user_agent(HEADLESS).expect("override");
        assert!(!over.user_agent.contains("Headless"));
        assert!(over.user_agent.contains("Chrome/126.0.0.0"));
    }

    #[test]
    fn clean_needs_a_chrome_user_agent() {
        assert_eq!(clean_user_agent("curl/8.0"), None);
    }

    #[test]
    fn custom_is_sent_as_typed_and_validated() {
        let over = UserAgentMode::Custom("  MyBot/1.0 ".to_owned())
            .override_for(MAC)
            .expect("override");
        assert_eq!(over.user_agent, "MyBot/1.0");
        assert_eq!(over.params(), json!({"userAgent": "MyBot/1.0"}));
        assert_eq!(
            UserAgentMode::Custom("  ".to_owned()).override_for(MAC),
            None
        );
        assert!(validate_custom_user_agent("a\nb").is_err());
        assert!(validate_custom_user_agent(&"x".repeat(MAX_CUSTOM_USER_AGENT + 1)).is_err());
        assert_eq!(validate_custom_user_agent(" ok/1 ").expect("valid"), "ok/1");
    }
}
