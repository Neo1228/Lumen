//! OpenAI-compatible audio transcription (`POST /audio/transcriptions`) over multipart form data.
//!
//! Used by composer dictation when the transcription endpoint engine is selected. The local
//! whisper-cli path lives in `lumen-state::dictation`; this module owns the HTTP upload and the
//! provider-key resolution so the state never reads credentials itself.

use std::time::Duration;

use serde_json::Value;

use crate::http::{is_success, new_agent, read_body_text, status_error};

/// Largest audio file uploaded: the OpenAI transcription API accepts up to 25 MiB.
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
/// Response cap for a transcription payload.
pub(crate) const MAX_TRANSCRIPT_BYTES: u64 = 1024 * 1024;
/// Default transcription model when the setting is empty.
pub const DEFAULT_TRANSCRIPTION_MODEL: &str = "whisper-1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BODY_TIMEOUT: Duration = Duration::from_secs(120);
const OPENAI_BASE_ENV: &str = "OPENAI_BASE_URL";
const OPENAI_DEFAULT_BASE: &str = "https://api.openai.com/v1";

/// Endpoint and key list chosen for one transcription request. Keys are never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct TranscriptionTarget {
    pub endpoint: String,
    pub keys: Vec<String>,
}

impl std::fmt::Debug for TranscriptionTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TranscriptionTarget")
            .field("endpoint", &self.endpoint)
            .field("keys", &self.keys.len())
            .finish()
    }
}

/// Pick the endpoint and keys for `provider` (the active chat provider), honouring an explicit
/// endpoint override from settings.
pub(crate) fn resolve_target(
    provider: &str,
    endpoint_override: &str,
    opengateway_bases: &[String],
    opengateway_keys: &[String],
    anthropic_keys: &[String],
    gemini_keys: &[String],
) -> Result<TranscriptionTarget, String> {
    let openai_keys = crate::config::openai_keys();
    let keys = pick_keys(
        provider,
        opengateway_keys,
        anthropic_keys,
        gemini_keys,
        &openai_keys,
    );
    let override_url = endpoint_override.trim().trim_end_matches('/');
    let endpoint = if !override_url.is_empty() {
        override_url.to_owned()
    } else {
        default_endpoint(provider, opengateway_bases, opengateway_keys.is_empty())?
    };
    if let Some(problem) =
        lumen_common::url_policy::transport_problem(&endpoint, "transcription endpoint")
    {
        return Err(problem);
    }
    Ok(TranscriptionTarget { endpoint, keys })
}

fn pick_keys(
    provider: &str,
    opengateway_keys: &[String],
    anthropic_keys: &[String],
    gemini_keys: &[String],
    openai_keys: &[String],
) -> Vec<String> {
    let primary: &[String] = match provider {
        "anthropic" => anthropic_keys,
        "gemini" => gemini_keys,
        "openai" => openai_keys,
        _ => opengateway_keys,
    };
    if !primary.is_empty() {
        return primary.to_vec();
    }
    let mut out: Vec<String> = Vec::new();
    for source in [openai_keys, opengateway_keys, anthropic_keys, gemini_keys] {
        for key in source {
            if !key.trim().is_empty() && !out.iter().any(|existing| existing == key) {
                out.push(key.clone());
            }
        }
    }
    out
}

fn default_endpoint(
    provider: &str,
    opengateway_bases: &[String],
    opengateway_keyless: bool,
) -> Result<String, String> {
    match provider {
        "openai" => {
            let base = std::env::var(OPENAI_BASE_ENV)
                .ok()
                .map(|value| value.trim().trim_end_matches('/').to_owned())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| OPENAI_DEFAULT_BASE.to_owned());
            let base = if lumen_common::url_policy::transport_problem(&base, "OPENAI_BASE_URL")
                .is_some()
                && !lumen_common::url_policy::insecure_allowed()
            {
                OPENAI_DEFAULT_BASE.to_owned()
            } else {
                base
            };
            Ok(format!("{base}/audio/transcriptions"))
        }
        "anthropic" | "gemini" => {
            if !opengateway_keyless && let Some(base) = opengateway_bases.first() {
                return Ok(format!(
                    "{}/audio/transcriptions",
                    base.trim_end_matches('/')
                ));
            }
            Err(format!(
                "The {provider} API does not offer OpenAI-compatible transcription. Enter a transcription endpoint in Settings > Chat & agent."
            ))
        }
        _ => {
            let base = opengateway_bases
                .first()
                .map(|base| base.trim_end_matches('/').to_owned())
                .ok_or_else(|| "No OpenGateway base URL is configured.".to_owned())?;
            Ok(format!("{base}/audio/transcriptions"))
        }
    }
}

/// Transcribe `wav` bytes at `endpoint` with the first key that succeeds.
///
/// `language` is an ISO-639-1 code or `"auto"` (omitted from the form when auto). The result is
/// the trimmed transcript text.
pub fn transcribe_audio(
    endpoint: &str,
    keys: &[String],
    model: &str,
    wav: &[u8],
    filename: &str,
    language: &str,
) -> Result<String, String> {
    let endpoint = endpoint.trim();
    if let Some(problem) =
        lumen_common::url_policy::transport_problem(endpoint, "transcription endpoint")
    {
        return Err(problem);
    }
    if wav.is_empty() {
        return Err("The recording is empty.".to_owned());
    }
    if wav.len() > MAX_AUDIO_BYTES {
        return Err(format!(
            "The recording is {} bytes; the transcription limit is {MAX_AUDIO_BYTES} bytes.",
            wav.len()
        ));
    }
    let keys: Vec<&String> = keys.iter().filter(|key| !key.trim().is_empty()).collect();
    if keys.is_empty() {
        return Err(
            "No provider API key is configured for transcription. Set OPENGATEWAY_API_KEY or OPENAI_API_KEY, or switch dictation to local Whisper."
                .to_owned(),
        );
    }
    let model = if model.trim().is_empty() {
        DEFAULT_TRANSCRIPTION_MODEL
    } else {
        model.trim()
    };
    let filename = if filename.trim().is_empty() {
        "dictation.wav"
    } else {
        filename.trim()
    };
    let body = build_multipart(&MultipartSpec {
        model,
        filename,
        language: if language.trim().eq_ignore_ascii_case("auto") {
            ""
        } else {
            language.trim()
        },
        wav,
    });
    let boundary = body.boundary.clone();
    let agent = new_agent(|config| {
        config
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_body(Some(BODY_TIMEOUT))
    });
    let mut last_error = String::from("Transcription failed.");
    for (index, key) in keys.iter().enumerate() {
        let builder = agent
            .post(endpoint)
            .header(
                "Content-Type",
                &format!("multipart/form-data; boundary={boundary}"),
            )
            .header("Accept", "application/json")
            .header("Authorization", &format!("Bearer {}", key.trim()));
        let mut resp = match builder.send(body.bytes.as_slice()) {
            Ok(resp) => resp,
            Err(err) => {
                last_error = format!("Transcription request failed: {err}");
                continue;
            }
        };
        let status = resp.status().as_u16();
        if !is_success(status) {
            let error = status_error(&mut resp, status);
            let retryable = matches!(status, 401 | 403 | 429 | 500 | 502 | 503 | 504);
            last_error = error.to_string();
            if retryable && index + 1 < keys.len() {
                continue;
            }
            return Err(last_error);
        }
        let text =
            read_body_text(&mut resp, MAX_TRANSCRIPT_BYTES).map_err(|err| err.to_string())?;
        return parse_transcript(&text);
    }
    Err(last_error)
}

struct MultipartSpec<'a> {
    model: &'a str,
    filename: &'a str,
    language: &'a str,
    wav: &'a [u8],
}

struct MultipartBody {
    boundary: String,
    bytes: Vec<u8>,
}

fn build_multipart(spec: &MultipartSpec<'_>) -> MultipartBody {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let boundary = format!("----lumen-dictation-{}-{nanos}", std::process::id());
    let mut bytes = Vec::with_capacity(spec.wav.len() + 512);
    let mut field = |name: &str, value: &str| {
        bytes.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        bytes.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        bytes.extend_from_slice(value.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    };
    field("model", spec.model);
    field("response_format", "json");
    if !spec.language.is_empty() {
        field("language", spec.language);
    }
    bytes.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    bytes.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n",
            spec.filename.replace('"', "")
        )
        .as_bytes(),
    );
    bytes.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    bytes.extend_from_slice(spec.wav);
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    MultipartBody { boundary, bytes }
}

fn parse_transcript(body: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(body).map_err(|err| {
        let preview: String = body.trim().chars().take(160).collect();
        format!("Transcription response was not JSON: {err} ({preview})")
    })?;
    value
        .get("text")
        .and_then(Value::as_str)
        .map(|text| text.trim().to_owned())
        .ok_or_else(|| "Transcription response did not include text.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn multipart_contains_fields_and_audio_bytes() {
        let body = build_multipart(&MultipartSpec {
            model: "whisper-1",
            filename: "clip.wav",
            language: "ko",
            wav: b"RIFFdata",
        });
        let text = String::from_utf8_lossy(&body.bytes);
        assert!(text.contains("name=\"model\"\r\n\r\nwhisper-1\r\n"));
        assert!(text.contains("name=\"language\"\r\n\r\nko\r\n"));
        assert!(
            text.contains("filename=\"clip.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n")
        );
        assert!(text.contains(&format!("--{}--\r\n", body.boundary)));
    }

    #[test]
    fn auto_language_is_omitted() {
        let body = build_multipart(&MultipartSpec {
            model: "whisper-1",
            filename: "clip.wav",
            language: "",
            wav: b"x",
        });
        let text = String::from_utf8_lossy(&body.bytes);
        assert!(!text.contains("name=\"language\""));
    }

    #[test]
    fn transcript_parses_text_and_rejects_missing_text() {
        assert_eq!(
            parse_transcript("{\"text\":\"  hello world \\n\"}").unwrap(),
            "hello world"
        );
        assert!(parse_transcript("{\"other\":1}").is_err());
        assert!(parse_transcript("not json").is_err());
    }

    #[test]
    fn transcribe_posts_multipart_and_returns_text() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (tx, rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut content_length = None;
            loop {
                let n = stream.read(&mut chunk).expect("read");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if content_length.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                    for line in head.lines() {
                        if let Some(value) = line.strip_prefix("content-length:") {
                            content_length = value.trim().parse::<usize>().ok();
                        }
                    }
                }
                if let Some(len) = content_length
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                    && buf.len() >= pos + 4 + len
                {
                    break;
                }
            }
            let _ = tx.send(buf);
            let body = "{\"text\":\"from the endpoint\"}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        });
        let endpoint = format!("http://{addr}/v1/audio/transcriptions");
        let keys = vec!["sk-test".to_owned()];
        let text = transcribe_audio(&endpoint, &keys, "whisper-1", b"RIFFdata", "clip.wav", "en")
            .expect("transcript");
        assert_eq!(text, "from the endpoint");
        let request = rx.recv().expect("request");
        let head_end = request
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("head");
        let head = String::from_utf8_lossy(&request[..head_end]);
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer sk-test")
        );
        assert!(
            head.to_ascii_lowercase()
                .contains("multipart/form-data; boundary=")
        );
        let body = String::from_utf8_lossy(&request[head_end + 4..]);
        assert!(body.contains("name=\"model\"\r\n\r\nwhisper-1"));
        assert!(body.contains("RIFFdata"));
        server.join().expect("server");
    }

    #[test]
    fn transcribe_retries_the_next_key_on_unauthorized() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let (status, body) = if attempt == 0 {
                    ("401 Unauthorized", "{\"error\":{\"message\":\"bad key\"}}")
                } else {
                    ("200 OK", "{\"text\":\"second key\"}")
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let endpoint = format!("http://{addr}/v1/audio/transcriptions");
        let keys = vec!["bad".to_owned(), "good".to_owned()];
        let text = transcribe_audio(&endpoint, &keys, "whisper-1", b"RIFF", "clip.wav", "auto")
            .expect("transcript");
        assert_eq!(text, "second key");
        server.join().expect("server");
    }

    #[test]
    fn empty_key_list_and_insecure_endpoint_are_refused_before_network() {
        let err = transcribe_audio(
            "https://x.test/audio",
            &[],
            "whisper-1",
            b"x",
            "a.wav",
            "en",
        )
        .expect_err("no key");
        assert!(err.contains("No provider API key"));
        let err = transcribe_audio(
            "http://remote.test/audio",
            &["k".to_owned()],
            "whisper-1",
            b"x",
            "a.wav",
            "en",
        )
        .expect_err("insecure");
        assert!(err.contains("plain http"));
    }
}
