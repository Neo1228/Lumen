//! Small helpers: base64 (for gist text files), safe slugs and random ids.

pub use lumen_common::base64::{decode as base64_decode, encode as base64_encode};

/// Lowercase ASCII slug for filenames (letters, digits, `-`).
#[must_use]
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "share".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub use lumen_common::random::hex as random_hex;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip_matches_rfc_4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        for input in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foobar",
            &[0, 255, 128, 1],
        ] {
            let encoded = base64_encode(input);
            assert_eq!(base64_decode(&encoded).as_deref(), Some(input));
        }
        assert_eq!(base64_decode("Zm9v!"), None);
        assert_eq!(base64_decode("Zg="), None);
    }
}
