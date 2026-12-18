//! Keep credentials out of anything Lumen shows or logs about an MCP server (warnings, crash
//! diagnostics built from the server's stderr, error text echoed by a server).

const MASK: &str = "***";
/// Names whose `name=value` / `name: value` / `"name":"value"` value is hidden.
const SECRET_WORDS: [&str; 7] = [
    "api_key",
    "apikey",
    "api-key",
    "token",
    "secret",
    "password",
    "authorization",
];

/// Replace every configured secret value, bearer tokens, `sk-...` keys and the value of any
/// `token=...`-like pair with `***`.
pub(super) fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets.iter().filter(|secret| secret.len() >= 4) {
        out = out.replace(secret.as_str(), MASK);
    }
    mask_pairs(&mask_prefixed(&out))
}

/// `Bearer abc`, `sk-abc...`, `ghp_abc...`, `xoxb-...`: the token after the marker.
fn mask_prefixed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = ["bearer ", "sk-", "ghp_", "gho_", "xoxb-", "xoxp-"]
            .iter()
            .filter_map(|marker| lower.find(marker).map(|at| (at, *marker)))
            .min_by_key(|(at, _)| *at);
        let Some((at, marker)) = hit else {
            out.push_str(rest);
            break;
        };
        let value_start = at + if marker == "bearer " { marker.len() } else { 0 };
        let tail = &rest[value_start..];
        let len = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')'))
            .unwrap_or(tail.len());
        // A short run after `sk-` is an ordinary word (`task-list`): only long values are credentials.
        if marker != "bearer " && len < 16 {
            out.push_str(&rest[..at + marker.len()]);
            rest = &rest[at + marker.len()..];
            continue;
        }
        out.push_str(&rest[..value_start]);
        out.push_str(MASK);
        rest = &tail[len..];
    }
    out
}

/// `password=hunter2`, `"token": "abc"`, `API_KEY: abc`.
fn mask_pairs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let hit = SECRET_WORDS
            .iter()
            .filter_map(|word| lower.find(word).map(|at| (at, word.len())))
            .min_by_key(|(at, _)| *at);
        let Some((at, word_len)) = hit else {
            out.push_str(rest);
            break;
        };
        let after_word = at + word_len;
        let tail = &rest[after_word..];
        // Skip a closing quote, spaces, then require `=` or `:` before the value.
        let trimmed = tail.trim_start_matches(['"', '\'', ' ']);
        let skipped = tail.len() - trimmed.len();
        let Some(separator) = trimmed.chars().next().filter(|c| matches!(c, '=' | ':')) else {
            out.push_str(&rest[..after_word]);
            rest = tail;
            continue;
        };
        let value = trimmed[separator.len_utf8()..].trim_start_matches([' ', '"', '\'']);
        let value_start = rest.len() - value.len();
        let len = value
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '&' | '}'))
            .unwrap_or(value.len());
        let _ = skipped;
        out.push_str(&rest[..value_start]);
        out.push_str(MASK);
        rest = &value[len..];
    }
    out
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
