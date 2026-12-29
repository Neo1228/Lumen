//! One-time Telegram pairing codes: the first person to send `pair NNNNNN` to a token-connected
//! bot claims it as its owner. Codes live in memory for an hour; five wrong guesses in an hour
//! lock guessing until the window passes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// How long one code stays valid, in seconds.
pub(crate) const CLAIM_TTL_SECS: u64 = 3600;
/// Length of the rolling wrong-guess window, in seconds.
pub(crate) const GUESS_WINDOW_SECS: u64 = 3600;
/// Wrong guesses allowed per bot in the window before guessing locks.
pub(crate) const MAX_WRONG: u32 = 5;

/// What a `pair …` message meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimCheck {
    /// The text matched the live code; the code is cleared.
    Match,
    /// The text was a code guess that did not match.
    Wrong,
    /// Too many wrong guesses in the window.
    Locked,
    /// The text is not a `pair <digits>` guess at all.
    NotAGuess,
}

#[derive(Debug)]
struct Live {
    code: String,
    issued_at: u64,
}

#[derive(Debug)]
struct Guesses {
    since: u64,
    wrong: u32,
}

/// The in-memory codes and wrong-guess windows.
#[derive(Debug, Default)]
pub struct Claims {
    codes: HashMap<String, Live>,
    guesses: HashMap<String, Guesses>,
}

fn next_code(bot_id: &str, now: u64) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::from(d.subsec_nanos()))
        .unwrap_or(0);
    let digest =
        lumen_common::hash::sha256_hex(format!("{bot_id}:{now}:{nanos}:{counter}").as_bytes());
    let value = u32::from_str_radix(digest.get(..8).unwrap_or("0"), 16).unwrap_or(0) % 1_000_000;
    format!("{value:06}")
}

impl Claims {
    /// The bot's current code (`pair NNNNNN`), issued if none is live.
    pub fn current(&mut self, bot_id: &str, now: u64) -> String {
        if let Some(live) = self.codes.get(bot_id)
            && now.saturating_sub(live.issued_at) < CLAIM_TTL_SECS
        {
            return live.code.clone();
        }
        let code = format!("pair {}", next_code(bot_id, now));
        self.codes.insert(
            bot_id.to_owned(),
            Live {
                code: code.clone(),
                issued_at: now,
            },
        );
        code
    }

    /// Check one message for `bot_id` at `now` (unix seconds).
    pub fn check(&mut self, bot_id: &str, text: &str, now: u64) -> ClaimCheck {
        let trimmed = text.trim();
        let mut words = trimmed.split_whitespace();
        let first = words.next().unwrap_or_default();
        let digits = words.next().unwrap_or_default();
        if !first.eq_ignore_ascii_case("pair")
            || digits.is_empty()
            || digits.len() > 12
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || words.next().is_some()
        {
            return ClaimCheck::NotAGuess;
        }
        let window = self.guesses.entry(bot_id.to_owned()).or_insert(Guesses {
            since: now,
            wrong: 0,
        });
        if now.saturating_sub(window.since) >= GUESS_WINDOW_SECS {
            window.since = now;
            window.wrong = 0;
        }
        if window.wrong >= MAX_WRONG {
            return ClaimCheck::Locked;
        }
        let matches = self.codes.get(bot_id).is_some_and(|live| {
            now.saturating_sub(live.issued_at) < CLAIM_TTL_SECS
                && live.code == format!("pair {digits}")
        });
        if matches {
            self.clear(bot_id);
            ClaimCheck::Match
        } else {
            if let Some(window) = self.guesses.get_mut(bot_id) {
                window.wrong += 1;
            }
            ClaimCheck::Wrong
        }
    }

    /// Forget the bot's code and wrong guesses (after a match or a manual clear).
    pub fn clear(&mut self, bot_id: &str) {
        self.codes.remove(bot_id);
        self.guesses.remove(bot_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_code_is_stable_and_expires_after_an_hour() {
        let mut claims = Claims::default();
        let code = claims.current("bot_1", 1000);
        assert!(code.starts_with("pair "));
        assert_eq!(code.len(), 11);
        assert_eq!(claims.current("bot_1", 2000), code);
        let next = claims.current("bot_1", 1000 + CLAIM_TTL_SECS);
        assert_ne!(next, code, "a new code is issued after expiry");
    }

    #[test]
    fn only_pair_digits_are_guesses_and_five_wrong_guesses_lock() {
        let mut claims = Claims::default();
        let code = claims.current("bot_1", 10);
        assert_eq!(claims.check("bot_1", "hello", 11), ClaimCheck::NotAGuess);
        assert_eq!(claims.check("bot_1", "pair abc", 11), ClaimCheck::NotAGuess);
        assert_eq!(claims.check("bot_1", "pair 1 2", 11), ClaimCheck::NotAGuess);
        let wrong = if code == "pair 000000" {
            "pair 000001"
        } else {
            "pair 000000"
        };
        for _ in 0..MAX_WRONG {
            assert_eq!(claims.check("bot_1", wrong, 20), ClaimCheck::Wrong);
        }
        assert_eq!(claims.check("bot_1", &code, 20), ClaimCheck::Locked);
        assert_eq!(claims.check("bot_1", &code, 20), ClaimCheck::Locked);
        // Past the hour window, guesses are admitted again; a fresh code then matches.
        let later = 20 + GUESS_WINDOW_SECS;
        let fresh = claims.current("bot_1", later);
        assert_eq!(claims.check("bot_1", wrong, later), ClaimCheck::Wrong);
        assert_eq!(claims.check("bot_1", &fresh, later), ClaimCheck::Match);
        // Matching clears the guesses too, so a new code can be used immediately.
        let fresh = claims.current("bot_1", 100);
        assert_eq!(claims.check("bot_1", &fresh, 101), ClaimCheck::Match);
    }
}
