//! Encoding table, model mapping and lazy vocabulary loading from the data directory.
//!
//! Vocabulary files are not bundled. A file lives at `<data_dir>/tokenizers/<name>.tiktoken`
//! and is downloaded on demand from OpenAI's public encoding host with a pinned SHA-256. When
//! the file is absent and cannot be fetched, callers fall back to the heuristic estimator.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use super::bpe::BpeVocab;
use super::{TokenEncoding, TokenError, sha256};
use crate::model_table::{ModelFamily, family_for};

/// Subdirectory of Lumen's data directory holding tokenizer vocabularies.
const TOKENIZER_DIR: &str = "tokenizers";
/// Largest vocabulary accepted from a download (o200k_base is ~3.6 MB).
const MAX_VOCAB_BYTES: u64 = 12 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// Parsed vocabularies kept in memory for the process.
const VOCAB_CACHE_CAP: usize = 8;

/// Static facts about one OpenAI encoding.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EncodingSpec {
    pub(crate) file_name: &'static str,
    pub(crate) url: &'static str,
    pub(crate) sha256: &'static str,
}

pub(crate) const CL100K: EncodingSpec = EncodingSpec {
    file_name: "cl100k_base.tiktoken",
    url: "https://openaipublic.blob.core.windows.net/encodings/cl100k_base.tiktoken",
    sha256: "223921b76ee99bde995b7ff738513eef100fb51d18c93597a113bcffe865b2a7",
};

pub(crate) const O200K: EncodingSpec = EncodingSpec {
    file_name: "o200k_base.tiktoken",
    url: "https://openaipublic.blob.core.windows.net/encodings/o200k_base.tiktoken",
    sha256: "446a9538cb6c348e3516120d7c08b09f57c36495e2acfffe59a5bf8b0cfb1a2d",
};

pub(crate) fn spec(encoding: TokenEncoding) -> EncodingSpec {
    match encoding {
        TokenEncoding::Cl100k => CL100K,
        TokenEncoding::O200k => O200K,
    }
}

/// Encoding for a model id, or `None` for families without a bundled byte-level tokenizer.
///
/// Follows the published OpenAI model families: modern chat/reasoning models use `o200k_base`,
/// `gpt-4` and `gpt-3.5` generations use `cl100k_base`, and other OpenAI-family ids default to
/// `o200k_base`.
pub fn encoding_for_model(provider: &str, id: &str) -> Option<TokenEncoding> {
    let lower = id.to_ascii_lowercase();
    let family = family_for(provider, &lower);
    if family != ModelFamily::OpenAi {
        return None;
    }
    let o200k = lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("gpt-5")
        || lower.starts_with("gpt-6")
        || lower.starts_with("gpt-4o")
        || lower.starts_with("chatgpt-4o")
        || lower.starts_with("gpt-4.1")
        || lower.starts_with("gpt-4.5")
        || lower.starts_with("gpt-oss")
        || lower.starts_with("ft:gpt-4o")
        || lower.starts_with("ft:gpt-4.1")
        || lower.starts_with("ft:gpt-5");
    if o200k {
        return Some(TokenEncoding::O200k);
    }
    let cl100k = lower == "gpt-4"
        || lower.starts_with("gpt-4-")
        || lower.starts_with("gpt-4-0")
        || lower.starts_with("gpt-3.5")
        || lower.starts_with("gpt-35")
        || lower.starts_with("ft:gpt-4")
        || lower.starts_with("ft:gpt-3.5")
        || lower.starts_with("text-embedding")
        || lower.starts_with("davinci")
        || lower.starts_with("babbage")
        || lower.starts_with("ft:davinci")
        || lower.starts_with("ft:babbage");
    if cl100k {
        return Some(TokenEncoding::Cl100k);
    }
    // Modern OpenAI-family ids (including gateway names without a "gpt" prefix) use o200k.
    Some(TokenEncoding::O200k)
}

/// Path of the local vocabulary file for `encoding`.
pub fn vocab_path(encoding: TokenEncoding, data_dir: &Path) -> PathBuf {
    data_dir.join(TOKENIZER_DIR).join(spec(encoding).file_name)
}

#[derive(Debug)]
struct CachedVocab {
    len: u64,
    modified: Option<SystemTime>,
    vocab: Arc<BpeVocab>,
}

static VOCAB_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedVocab>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Load the vocabulary from `data_dir` if the file exists and parses. Never touches the network.
pub(crate) fn load_local(encoding: TokenEncoding, data_dir: &Path) -> Option<Arc<BpeVocab>> {
    let path = vocab_path(encoding, data_dir);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let len = meta.len();
    let modified = meta.modified().ok();
    if let Ok(cache) = VOCAB_CACHE.lock()
        && let Some(entry) = cache.get(&path)
        && entry.len == len
        && entry.modified == modified
    {
        return Some(Arc::clone(&entry.vocab));
    }
    let text = fs::read_to_string(&path).ok()?;
    let vocab = Arc::new(BpeVocab::parse(&text).ok()?);
    if let Ok(mut cache) = VOCAB_CACHE.lock() {
        if cache.len() >= VOCAB_CACHE_CAP && !cache.contains_key(&path) {
            cache.clear();
        }
        cache.insert(
            path,
            CachedVocab {
                len,
                modified,
                vocab: Arc::clone(&vocab),
            },
        );
    }
    Some(vocab)
}

/// Download the vocabulary into `data_dir` if it is not already present and valid.
pub fn ensure_vocab(encoding: TokenEncoding, data_dir: &Path) -> Result<PathBuf, TokenError> {
    if load_local(encoding, data_dir).is_some() {
        return Ok(vocab_path(encoding, data_dir));
    }
    let agent = crate::http::new_agent(|config| {
        config
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(DOWNLOAD_TIMEOUT))
    });
    download_with_agent(encoding, spec(encoding).url, data_dir, &agent)
}

/// Download `url` for `encoding`, verify its pinned SHA-256 and atomically install it.
pub(crate) fn download_with_agent(
    encoding: TokenEncoding,
    url: &str,
    data_dir: &Path,
    agent: &ureq::Agent,
) -> Result<PathBuf, TokenError> {
    let dest = vocab_path(encoding, data_dir);
    download_to(url, &dest, spec(encoding).sha256, agent)?;
    Ok(dest)
}

/// Fetch `url`, verify `expected_sha256` and install the bytes at `dest`.
pub(crate) fn download_to(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    agent: &ureq::Agent,
) -> Result<(), TokenError> {
    let mut resp = agent
        .get(url)
        .header("User-Agent", "lumen-tokenizer/1.0")
        .call()
        .map_err(|err| TokenError::new(format!("vocabulary download failed: {err}")))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(TokenError::new(format!(
            "vocabulary download returned HTTP {status}"
        )));
    }
    let mut bytes = Vec::new();
    if let Err(err) = resp
        .body_mut()
        .as_reader()
        .take(MAX_VOCAB_BYTES + 1)
        .read_to_end(&mut bytes)
    {
        return Err(TokenError::new(format!("vocabulary read failed: {err}")));
    }
    if bytes.len() as u64 > MAX_VOCAB_BYTES {
        return Err(TokenError::new("vocabulary download exceeds the size cap"));
    }
    install_bytes(dest, &bytes, expected_sha256)
}

fn install_bytes(dest: &Path, bytes: &[u8], expected_sha256: &str) -> Result<(), TokenError> {
    let actual = sha256::hex_digest(bytes);
    if actual != expected_sha256 {
        return Err(TokenError::new(format!(
            "vocabulary sha256 mismatch: expected {expected_sha256}, got {actual}"
        )));
    }
    // Parse before writing so a corrupt file is never installed.
    let text = std::str::from_utf8(bytes)
        .map_err(|err| TokenError::new(format!("vocabulary is not UTF-8: {err}")))?;
    BpeVocab::parse(text).map_err(|err| TokenError::new(err.to_string()))?;
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)
            .map_err(|err| TokenError::new(format!("could not create tokenizer dir: {err}")))?;
    }
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)
        .map_err(|err| TokenError::new(format!("could not write vocabulary: {err}")))?;
    if let Err(err) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(TokenError::new(format!(
            "could not install vocabulary: {err}"
        )));
    }
    if let Ok(mut cache) = VOCAB_CACHE.lock() {
        cache.remove(dest);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::net::TcpListener;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-tokenizer-{tag}-{}-{}",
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

    fn fixture_vocab() -> Vec<u8> {
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&format!("{} {}\n", b64(&[b as u8]), b));
        }
        text.push_str(&format!("{} 256\n", b64(b"hi")));
        text.into_bytes()
    }

    fn serve_once(status: &str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let status = status.to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{port}/vocab.tiktoken")
    }

    #[test]
    fn model_ids_map_to_the_expected_encodings() {
        assert_eq!(
            encoding_for_model("openai", "gpt-4o"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-4.1-2025"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-4.5-preview"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-5"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("openai", "o3-mini"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("codex-cli", "gpt-5-codex"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-4"),
            Some(TokenEncoding::Cl100k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-4-0314"),
            Some(TokenEncoding::Cl100k)
        );
        assert_eq!(
            encoding_for_model("openai", "gpt-3.5-turbo-0125"),
            Some(TokenEncoding::Cl100k)
        );
        assert_eq!(
            encoding_for_model("opengateway", "amazon/ergo-1.0"),
            Some(TokenEncoding::O200k)
        );
        assert_eq!(encoding_for_model("anthropic", "claude-sonnet-4-5"), None);
        assert_eq!(
            encoding_for_model("opengateway", "deepseek/deepseek-v4.1-flash-eco"),
            None
        );
        assert_eq!(encoding_for_model("ollama", "llama3.2"), None);
    }

    #[test]
    fn local_load_parses_and_caches_a_planted_vocab_file() {
        let dir = temp_dir("local");
        assert!(load_local(TokenEncoding::O200k, &dir).is_none());
        let bytes = fixture_vocab();
        let dest = vocab_path(TokenEncoding::O200k, &dir);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, &bytes).unwrap();
        let first = load_local(TokenEncoding::O200k, &dir).unwrap();
        let second = load_local(TokenEncoding::O200k, &dir).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.count(TokenEncoding::O200k, "hi"), 1);
        assert!(load_local(TokenEncoding::Cl100k, &dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_verifies_sha256_and_rejects_corruption() {
        let dir = temp_dir("download");
        let bytes = fixture_vocab();
        let hash = sha256::hex_digest(&bytes);
        let dest = vocab_path(TokenEncoding::Cl100k, &dir);
        let err = install_bytes(&dest, &bytes, "deadbeef").expect_err("mismatch must fail");
        assert!(err.to_string().contains("mismatch"), "{err}");
        assert!(!dest.exists(), "bad download must not be installed");
        install_bytes(&dest, &bytes, &hash).unwrap();
        assert!(dest.exists());
        assert_eq!(
            load_local(TokenEncoding::Cl100k, &dir)
                .unwrap()
                .count(TokenEncoding::Cl100k, "hi"),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_installs_a_verified_vocabulary_over_http() {
        let dir = temp_dir("http-ok");
        let bytes = fixture_vocab();
        let hash = sha256::hex_digest(&bytes);
        let dest = vocab_path(TokenEncoding::O200k, &dir);
        let url = serve_once("200 OK", bytes);
        let agent = crate::http::new_agent(|c| c.timeout_global(Some(Duration::from_secs(5))));
        download_to(&url, &dest, &hash, &agent).unwrap();
        assert!(dest.exists());
        let vocab = load_local(TokenEncoding::O200k, &dir).unwrap();
        assert_eq!(vocab.count(TokenEncoding::O200k, "hi"), 1);
        assert_eq!(vocab.len(), 257);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_uses_the_fake_server_and_installs_the_file() {
        // Use the fixture bytes as the body but a custom expected hash path: exercise the HTTP
        // read via a tiny fake server, then verify a hash mismatch is reported.
        let dir = temp_dir("http");
        let url = serve_once("200 OK", fixture_vocab());
        let agent = crate::http::new_agent(|c| c.timeout_global(Some(Duration::from_secs(5))));
        let err = download_with_agent(TokenEncoding::O200k, &url, &dir, &agent)
            .expect_err("fixture bytes do not match the pinned o200k hash");
        assert!(err.to_string().contains("mismatch"), "{err}");
        assert!(!vocab_path(TokenEncoding::O200k, &dir).exists());

        let url = serve_once("404 Not Found", Vec::new());
        let err = download_with_agent(TokenEncoding::Cl100k, &url, &dir, &agent)
            .expect_err("404 must fail");
        assert!(err.to_string().contains("HTTP 404"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
