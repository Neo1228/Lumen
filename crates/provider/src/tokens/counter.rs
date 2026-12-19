//! `TokenCounter`: exact local BPE when the model has a loaded vocabulary, calibrated heuristic
//! otherwise. Owns bounded caches and the persisted calibration file.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use super::bpe::BpeVocab;
use super::calibration::TokenCalibration;
use super::{CountKind, TokenCount, TokenEncoding, TokenError, estimate_for_family, vocab};
use crate::model_table::{ModelFamily, family_for};

/// Maximum entries in the per-text exact-count cache before it resets.
const TEXT_CACHE_CAP: usize = 4096;

#[derive(Debug)]
struct TextCache {
    entries: HashMap<(TokenEncoding, u64, usize), usize>,
}

impl TextCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

/// Token counting service bound to one data directory.
#[derive(Debug)]
pub struct TokenCounter {
    data_dir: PathBuf,
    calibration: Mutex<TokenCalibration>,
    texts: Mutex<TextCache>,
}

impl TokenCounter {
    /// Open a counter using vocabulary files and calibration under `data_dir`.
    pub fn new(data_dir: PathBuf) -> Self {
        let calibration = TokenCalibration::load(&data_dir);
        Self {
            data_dir,
            calibration: Mutex::new(calibration),
            texts: Mutex::new(TextCache::new()),
        }
    }

    /// Data directory used for vocabularies and calibration.
    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// Encoding for `(provider, id)`, when the model uses an OpenAI-family tokenizer.
    pub fn encoding_for(&self, provider: &str, id: &str) -> Option<TokenEncoding> {
        vocab::encoding_for_model(provider, id)
    }

    /// True when the vocabulary for `encoding` is already present locally.
    pub fn vocab_ready(&self, encoding: TokenEncoding) -> bool {
        vocab::load_local(encoding, &self.data_dir).is_some()
    }

    /// Download and verify the vocabulary for `encoding` (no-op when already present).
    pub fn ensure_vocab(&self, encoding: TokenEncoding) -> Result<(), TokenError> {
        vocab::ensure_vocab(encoding, &self.data_dir).map(|_| ())
    }

    /// Count `text` for the model `(provider, id)`.
    ///
    /// Returns an exact byte-level BPE count when the model has an OpenAI-family encoding and
    /// its vocabulary is present locally; otherwise a calibrated heuristic estimate.
    pub fn count_text(&self, provider: &str, id: &str, text: &str) -> TokenCount {
        if text.is_empty() {
            return TokenCount {
                tokens: 0,
                kind: CountKind::Exact,
            };
        }
        if let Some(encoding) = self.encoding_for(provider, id)
            && let Some(vocab) = vocab::load_local(encoding, &self.data_dir)
        {
            let tokens = self.exact_cached(encoding, &vocab, text);
            return TokenCount {
                tokens,
                kind: CountKind::Exact,
            };
        }
        let family = family_for(provider, id);
        let raw = estimate_for_family(family, text);
        let tokens = {
            let guard = lock(&self.calibration);
            guard.apply(family, raw)
        };
        TokenCount {
            tokens,
            kind: CountKind::Estimated,
        }
    }

    /// Exact local count for `encoding`, if its vocabulary is installed.
    pub fn count_exact(&self, encoding: TokenEncoding, text: &str) -> Option<usize> {
        if text.is_empty() {
            return Some(0);
        }
        let vocab = vocab::load_local(encoding, &self.data_dir)?;
        Some(self.exact_cached(encoding, &vocab, text))
    }

    fn exact_cached(&self, encoding: TokenEncoding, vocab: &BpeVocab, text: &str) -> usize {
        let key = (encoding, hash_text(text), text.len());
        {
            let cache = lock(&self.texts);
            if let Some(tokens) = cache.entries.get(&key) {
                return *tokens;
            }
        }
        let tokens = vocab.count(encoding, text);
        let mut cache = lock(&self.texts);
        if cache.entries.len() >= TEXT_CACHE_CAP {
            cache.entries.clear();
        }
        cache.entries.insert(key, tokens);
        tokens
    }

    /// Fold one measured input-token count into the family calibration and persist it.
    ///
    /// Returns `true` when the calibration changed.
    pub fn record_measured(
        &self,
        provider: &str,
        id: &str,
        heuristic: usize,
        measured: usize,
    ) -> bool {
        let family = family_for(provider, id);
        let (changed, snapshot) = {
            let mut guard = lock(&self.calibration);
            let before = guard.factor_for(family);
            guard.record(family, heuristic, measured);
            let after = guard.factor_for(family);
            (after != before, guard.clone())
        };
        if changed {
            let _ = snapshot.save(&self.data_dir);
        }
        changed
    }

    /// Current calibration factor for a family (`1.0` with no measurements).
    pub fn calibration_factor(&self, family: ModelFamily) -> f64 {
        lock(&self.calibration).factor_for(family)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::SystemTime;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-counter-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn b64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let a = chunk[0];
            let b = *chunk.get(1).unwrap_or(&0);
            let c = *chunk.get(2).unwrap_or(&0);
            out.push(ALPHABET[(a >> 2) as usize] as char);
            out.push(ALPHABET[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[(c & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn plant_vocab(dir: &std::path::Path, encoding: TokenEncoding) {
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&format!("{} {}\n", b64(&[b as u8]), b));
        }
        text.push_str(&format!("{} 256\n", b64(b"hi")));
        let path = vocab::vocab_path(encoding, dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn exact_when_vocab_is_present_and_estimated_without_it() {
        let dir = temp_dir("exact");
        let counter = TokenCounter::new(dir.clone());
        assert!(!counter.vocab_ready(TokenEncoding::O200k));
        let estimated = counter.count_text("openai", "gpt-5", "hello world");
        assert_eq!(estimated.kind, CountKind::Estimated);
        assert!(estimated.tokens > 0);

        plant_vocab(&dir, TokenEncoding::O200k);
        assert!(counter.vocab_ready(TokenEncoding::O200k));
        let exact = counter.count_text("openai", "gpt-5", "hi");
        assert_eq!(exact.kind, CountKind::Exact);
        assert_eq!(exact.tokens, 1);
        // Repeated call uses the text cache and stays exact.
        assert_eq!(counter.count_text("openai", "gpt-5", "hi").tokens, 1);
        // A different encoding is still absent and stays estimated.
        let other = counter.count_text("openai", "gpt-4", "hi");
        assert_eq!(other.kind, CountKind::Estimated);
        // Non-OpenAI models never use the OpenAI vocabulary.
        let claude = counter.count_text("anthropic", "claude-sonnet-4-5", "hi");
        assert_eq!(claude.kind, CountKind::Estimated);
        assert_eq!(
            counter.count_text("openai", "gpt-5", ""),
            TokenCount {
                tokens: 0,
                kind: CountKind::Exact
            }
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn calibration_changes_estimated_counts_and_persists() {
        let dir = temp_dir("calibration");
        let counter = TokenCounter::new(dir.clone());
        let text = "word ".repeat(200);
        let base = counter.count_text("opengateway", "deepseek/deepseek-v4.1-flash-eco", &text);
        assert_eq!(base.kind, CountKind::Estimated);
        assert!(counter.record_measured(
            "opengateway",
            "deepseek/deepseek-v4.1-flash-eco",
            base.tokens,
            base.tokens * 2
        ));
        let calibrated =
            counter.count_text("opengateway", "deepseek/deepseek-v4.1-flash-eco", &text);
        assert_eq!(calibrated.kind, CountKind::Estimated);
        assert!(
            calibrated.tokens > base.tokens,
            "{} vs {}",
            calibrated.tokens,
            base.tokens
        );

        let reopened = TokenCounter::new(dir.clone());
        assert!(reopened.calibration_factor(ModelFamily::DeepSeek) > 1.0);
        assert_eq!(
            reopened
                .count_text("opengateway", "deepseek/deepseek-v4.1-flash-eco", &text)
                .tokens,
            calibrated.tokens
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
