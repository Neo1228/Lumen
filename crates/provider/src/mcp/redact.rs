//! Keep credentials out of anything Lumen shows or logs about an MCP server (warnings, crash
//! diagnostics built from the server's stderr, error text echoed by a server).

const MASK: &str = "***";

/// Replace every configured secret value and what the shared scanner hides in diagnostics with
/// `***`.
pub(super) fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets.iter().filter(|secret| secret.len() >= 4) {
        out = out.replace(secret.as_str(), MASK);
    }
    lumen_common::secrets::scan::redact_loose(&out, MASK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_secret_values_and_common_token_shapes_are_masked() {
        let secrets = vec!["s3cr3t-value".to_string(), "ab".to_string()];
        let text = "auth failed for s3cr3t-value; Authorization: Bearer abc.def.ghi \
                    key=sk-proj-ABCDEFGHIJKLMNOPQRSTUV and \"password\": \"hunter2\" token=xyz&next=1 ab";
        let masked = redact(text, &secrets);
        for leaked in [
            "s3cr3t-value",
            "abc.def.ghi",
            "ABCDEFGHIJKLMNOPQRSTUV",
            "hunter2",
            "xyz",
        ] {
            assert!(!masked.contains(leaked), "{leaked} leaked: {masked}");
        }
        assert!(masked.contains("auth failed for ***"), "{masked}");
        assert!(
            masked.contains("next=1"),
            "unrelated text is kept: {masked}"
        );
        // Values shorter than four bytes are not treated as secrets (they would mask ordinary text).
        assert!(masked.ends_with(" ab"), "{masked}");
    }

    #[test]
    fn ordinary_words_survive() {
        let text = "task-list tokenizer: ready; no secrets here, listing /tmp/work";
        assert_eq!(redact(text, &[]), text);
        assert_eq!(redact("", &[]), "");
    }
}
