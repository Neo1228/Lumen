//! Token counting: exact byte-level BPE for OpenAI-family models, provider count endpoints for
//! Anthropic and Gemini, and a calibrated character-class heuristic as the offline fallback.
//!
//! Vocabularies are never embedded in the binary. They are loaded lazily from
//! `<data_dir>/tokenizers/` and downloaded on demand with a pinned SHA-256; when a file is
//! missing or offline, counts fall back to the heuristic and callers label them `estimated`.
//!
//! The heuristic counts characters by class (word, punctuation, whitespace, CJK, other
//! non-ASCII) and weights them per family. It is intentionally conservative and monotonic:
//! larger text never estimates fewer tokens, and code/CJK cost more per character than prose.
//! Measured provider input tokens refine it per family through [`TokenCalibration`].

use std::fmt;

use crate::model_table::{ModelFamily, family_for};

mod base64;
mod bpe;
mod calibration;
mod counter;
mod remote;
mod sha256;
mod vocab;

/// Write `bytes` to `path` and flush them to disk, so a later rename installs complete content.
fn write_synced(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub use calibration::{CalibrationEntry, TokenCalibration};
pub use counter::TokenCounter;
pub use remote::{count_remote_provider, provider_count_available};
pub use vocab::{encoding_for_model, ensure_vocab, vocab_path};

/// Byte-level encoding used by an OpenAI-family tokenizer.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TokenEncoding {
    Cl100k,
    O200k,
}

impl TokenEncoding {
    /// Published encoding name (`cl100k_base`, `o200k_base`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Cl100k => "cl100k_base",
            Self::O200k => "o200k_base",
        }
    }
}

/// Whether a count comes from a tokenizer/endpoint or from the heuristic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountKind {
    Exact,
    Estimated,
}

impl CountKind {
    /// Short label shown by the context indicator.
    pub fn label(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Estimated => "estimated",
        }
    }

    pub fn is_exact(self) -> bool {
        self == Self::Exact
    }
}

/// One token count with its provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenCount {
    pub tokens: usize,
    pub kind: CountKind,
}

impl TokenCount {
    pub fn exact(tokens: usize) -> Self {
        Self {
            tokens,
            kind: CountKind::Exact,
        }
    }

    pub fn estimated(tokens: usize) -> Self {
        Self {
            tokens,
            kind: CountKind::Estimated,
        }
    }
}

/// Failure from vocabulary loading/downloading or a provider count endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenError {
    message: String,
}

impl TokenError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TokenError {}

/// Thousandths of a token per character for one family.
struct Weights {
    word: u32,
    space: u32,
    newline: u32,
    punct: u32,
    cjk: u32,
    other: u32,
}

fn weights(family: ModelFamily) -> Weights {
    match family {
        ModelFamily::DeepSeek => Weights {
            word: 265,
            space: 40,
            newline: 250,
            punct: 560,
            cjk: 600,
            other: 540,
        },
        ModelFamily::Claude => Weights {
            word: 275,
            space: 45,
            newline: 270,
            punct: 580,
            cjk: 900,
            other: 560,
        },
        ModelFamily::OpenAi => Weights {
            word: 250,
            space: 50,
            newline: 300,
            punct: 600,
            cjk: 1_000,
            other: 600,
        },
        ModelFamily::Llama => Weights {
            word: 300,
            space: 55,
            newline: 320,
            punct: 650,
            cjk: 1_100,
            other: 650,
        },
        ModelFamily::Generic => Weights {
            word: 260,
            space: 50,
            newline: 300,
            punct: 600,
            cjk: 1_000,
            other: 600,
        },
    }
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

/// Estimated tokens of `text` for `family`; empty text is zero and non-empty text is at least one.
pub fn estimate_for_family(family: ModelFamily, text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let w = weights(family);
    let mut milli: u64 = 0;
    for c in text.chars() {
        let weight = if c == '\n' || c == '\r' || c == '\t' {
            w.newline
        } else if c == ' ' {
            w.space
        } else if c.is_ascii_alphanumeric() || c == '_' {
            w.word
        } else if c.is_ascii() {
            w.punct
        } else if is_cjk(c) {
            w.cjk
        } else {
            w.other
        };
        milli = milli.saturating_add(u64::from(weight));
    }
    let tokens = milli.div_ceil(1_000) as usize;
    tokens.max(1)
}

/// Estimated tokens of `text` for the model `(provider, id)`.
pub fn estimate_tokens(provider: &str, id: &str, text: &str) -> usize {
    estimate_for_family(family_for(provider, id), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_zero_and_text_is_at_least_one_token() {
        for family in [
            ModelFamily::DeepSeek,
            ModelFamily::Claude,
            ModelFamily::OpenAi,
            ModelFamily::Llama,
            ModelFamily::Generic,
        ] {
            assert_eq!(estimate_for_family(family, ""), 0);
            assert_eq!(estimate_for_family(family, "a"), 1);
        }
    }

    #[test]
    fn estimates_grow_monotonically_with_length() {
        for family in [
            ModelFamily::DeepSeek,
            ModelFamily::Claude,
            ModelFamily::OpenAi,
            ModelFamily::Llama,
            ModelFamily::Generic,
        ] {
            let short = estimate_for_family(family, "fn main() {}");
            let long = estimate_for_family(family, "fn main() { println!(\"hello world\"); }");
            assert!(long > short, "{family:?}: {short} vs {long}");
        }
    }

    #[test]
    fn each_family_adapts_to_cjk_and_code_weights() {
        let cjk = "这是一个用于测试分词器的中文句子";
        let ascii = "this is an english sentence used for token estimation";
        let deepseek_cjk = estimate_for_family(ModelFamily::DeepSeek, cjk);
        let openai_cjk = estimate_for_family(ModelFamily::OpenAi, cjk);
        let llama_cjk = estimate_for_family(ModelFamily::Llama, cjk);
        assert!(deepseek_cjk < openai_cjk, "{deepseek_cjk} vs {openai_cjk}");
        assert!(openai_cjk < llama_cjk, "{openai_cjk} vs {llama_cjk}");

        let deepseek_ascii = estimate_for_family(ModelFamily::DeepSeek, ascii);
        let llama_ascii = estimate_for_family(ModelFamily::Llama, ascii);
        assert!(
            deepseek_ascii <= llama_ascii,
            "{deepseek_ascii} vs {llama_ascii}"
        );

        // Punctuation-heavy code estimates more tokens than prose of the same length.
        let prose = "a".repeat(40);
        let code = "({});=>".repeat(7);
        assert!(
            estimate_for_family(ModelFamily::OpenAi, &code)
                > estimate_for_family(ModelFamily::OpenAi, &prose)
        );
    }

    #[test]
    fn english_prose_lands_near_four_chars_per_token() {
        let prose = "The quick brown fox jumps over the lazy dog while reading source files.";
        let estimated = estimate_tokens("opengateway", "deepseek/deepseek-v4.1-flash-eco", prose);
        let chars = prose.chars().count();
        assert!(
            estimated >= chars / 5 && estimated <= chars / 3,
            "{estimated} tokens for {chars} chars"
        );
    }

    #[test]
    fn count_kind_labels_and_error_display_are_stable() {
        assert_eq!(CountKind::Exact.label(), "exact");
        assert_eq!(CountKind::Estimated.label(), "estimated");
        assert!(CountKind::Exact.is_exact());
        assert!(!CountKind::Estimated.is_exact());
        assert_eq!(TokenEncoding::O200k.name(), "o200k_base");
        assert_eq!(TokenEncoding::Cl100k.name(), "cl100k_base");
        assert_eq!(TokenError::new("boom").to_string(), "boom");
        assert_eq!(TokenCount::exact(3).kind, CountKind::Exact);
        assert_eq!(TokenCount::estimated(4).tokens, 4);
    }
}
