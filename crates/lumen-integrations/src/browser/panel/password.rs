//! The masked password field of the HTTP auth prompt.

use super::model::BrowserUi;

/// Character shown in the password field instead of the typed text.
const MASK_CHAR: char = '•';

/// The password after the field showed `shown`: leading masks are kept characters
/// of `real`, any other characters are newly typed text.
pub fn apply_masked_edit(real: &str, shown: &str) -> String {
    let kept = shown.chars().take_while(|c| *c == MASK_CHAR).count();
    let typed: String = shown.chars().skip(kept).collect();
    let mut out: String = real.chars().take(kept).collect();
    out.push_str(&typed);
    out
}

/// What the password field displays for `real`.
fn masked(real: &str) -> String {
    real.chars().map(|_| MASK_CHAR).collect()
}

impl BrowserUi {
    /// Text of the password field: one mask per typed character.
    pub fn prompt_pass_shown(&self) -> String {
        masked(&self.prompt_pass)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_edits_keep_real_text() {
        for (real, shown, want) in [
            ("abc", "•••d", "abcd"),
            ("abc", "••", "ab"),
            ("abc", "", ""),
            ("", "xy", "xy"),
            ("abc", "•••", "abc"),
        ] {
            assert_eq!(apply_masked_edit(real, shown), want, "{real}/{shown}");
        }
        assert_eq!(masked("añb"), "•••");
    }
}
