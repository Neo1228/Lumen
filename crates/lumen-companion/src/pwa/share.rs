//! Unlisted share links served by the companion: `GET /s/<id>/<token>` (landing page),
//! `/s/<id>/<token>/manifest.json`, and `/s/<id>/<token>/bundle.lumenshare`.
//!
//! These routes are outside device pairing auth by design: the 128-bit token in the path is the
//! capability. Lookup compares the token in constant time, refuses revoked and expired links, and
//! throttles repeated misses per link id.

use std::time::{Duration, Instant};

use lumen_share::ShareStore;

use super::http::{HttpError, Request, Response};
use super::inner::Inner;

const RATE_WINDOW: Duration = Duration::from_secs(60);
const RATE_LIMIT: u32 = 120;

/// Parse `/s/<id>/<token>[.suffix]`; `None` for malformed paths.
pub(crate) fn parse_path(path: &str) -> Option<(&str, &str, ShareFile)> {
    let rest = path.strip_prefix("/s/")?;
    let (id, tail) = rest.split_once('/')?;
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let (token, file) = match tail.split_once('/') {
        Some((token, name)) => (token, ShareFile::parse(name)?),
        None => (tail, ShareFile::Landing),
    };
    if token.len() < 16
        || token.len() > 128
        || !token
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-' || b == b'_')
    {
        return None;
    }
    Some((id, token, file))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShareFile {
    Landing,
    Bundle,
    Manifest,
}

impl ShareFile {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "" | "index.html" => Some(Self::Landing),
            "bundle.lumenshare" => Some(Self::Bundle),
            "manifest.json" => Some(Self::Manifest),
            _ => None,
        }
    }
}

pub(crate) fn handle(inner: &Inner, path: &str, _req: &Request) -> Result<Response, HttpError> {
    let Some((id, token, file)) = parse_path(path) else {
        return Err(HttpError::new(404, "not found"));
    };
    if !allow_request(inner, id) {
        return Err(HttpError::new(429, "too many requests"));
    }
    let store = ShareStore::new(&inner.config.data_dir);
    let now = lumen_core::timeutil::now_secs();
    let Some((link, bytes)) = store
        .read_companion_bundle(id, token, now)
        .map_err(|err| HttpError::internal(err.to_string()))?
    else {
        return Err(HttpError::new(404, "not found"));
    };
    match file {
        ShareFile::Bundle => Ok(Response {
            status: 200,
            content_type: "application/gzip",
            headers: vec![
                ("Cache-Control", "no-store".into()),
                (
                    "Content-Disposition",
                    format!(
                        "attachment; filename=\"{}.lumenshare\"",
                        lumen_share::util::slug(&link.name)
                    )
                    .into(),
                ),
            ],
            body: bytes.into(),
        }),
        ShareFile::Manifest => {
            let unpacked = lumen_share::bundle::unpack(&bytes)
                .map_err(|err| HttpError::internal(err.to_string()))?;
            let body = serde_json::to_vec(&unpacked.manifest)
                .map_err(|err| HttpError::internal(err.to_string()))?;
            Ok(Response {
                status: 200,
                content_type: super::http::JSON_MEDIA_TYPE,
                headers: vec![("Cache-Control", "no-store".into())],
                body: body.into(),
            })
        }
        ShareFile::Landing => {
            let unpacked = lumen_share::bundle::unpack(&bytes)
                .map_err(|err| HttpError::internal(err.to_string()))?;
            let base = format!("/s/{id}/{token}");
            let install = format!(
                "lumen skills install {}/bundle.lumenshare",
                public_base(inner, &base)
            );
            let html = landing_html(&link, &unpacked, &install);
            Ok(Response {
                status: 200,
                content_type: "text/html; charset=utf-8",
                headers: vec![
                    ("Cache-Control", "no-store".into()),
                    (
                        "Content-Security-Policy",
                        "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"
                            .into(),
                    ),
                ],
                body: html.into_bytes().into(),
            })
        }
    }
}

fn public_base(inner: &Inner, path: &str) -> String {
    let scheme = if inner.tls.mode == super::tls::TlsMode::Https {
        "https"
    } else {
        "http"
    };
    let host = inner.config.bind.strip_prefix("0.0.0.0:").map_or_else(
        || inner.config.bind.clone(),
        |port| format!("localhost:{port}"),
    );
    format!("{scheme}://{host}{path}")
}

fn landing_html(
    link: &lumen_share::SharedLink,
    unpacked: &lumen_share::UnpackedBundle,
    install: &str,
) -> String {
    let name = escape(&link.name);
    let kind = escape(unpacked.manifest.kind.slug());
    let description = escape(&unpacked.manifest.description);
    let mut rows = String::new();
    for entry in &unpacked.manifest.entries {
        let path = escape(&entry.path);
        let size = entry.size;
        let executable = if entry.executable {
            " · executable"
        } else {
            ""
        };
        rows.push_str(&format!(
            "<li><code>{path}</code> <span>{size} bytes{executable}</span></li>"
        ));
    }
    let expiry = match link.expires_at {
        Some(at) => format!("This link expires at Unix time {at}."),
        None => "This link does not expire.".to_owned(),
    };
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{name} — Lumen share</title><style>body{{font:15px system-ui,sans-serif;max-width:760px;margin:40px auto;padding:0 20px;line-height:1.5}}code,pre{{background:#111;color:#eee;padding:2px 5px;border-radius:4px}}pre{{padding:12px;overflow:auto}}li{{margin:4px 0}}li span{{color:#777;font-size:13px}}</style></head><body><h1>{name}</h1><p>{description}</p><p><strong>{kind}</strong> bundle · {count} files · {expiry}</p><p><a href=\"{base}/bundle.lumenshare\">Download bundle</a> · <a href=\"{base}/manifest.json\">Manifest</a></p><h2>Install</h2><pre>{install}</pre><h2>Files</h2><ul>{rows}</ul><p>Anyone with this link can inspect and install it while it is active. Revoke it in Lumen → Settings → Sharing.</p></body></html>",
        count = unpacked.manifest.entries.len(),
        base = format!("/s/{}/{}", escape(&link.id), escape(&link.token)),
        expiry = expiry,
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Per-link sliding window limiter (in memory, bounded to the ids currently presented).
fn allow_request(inner: &Inner, id: &str) -> bool {
    let mut guard = match inner.share_hits.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let now = Instant::now();
    if guard.len() > 256 {
        guard.retain(|_, (start, _)| now.duration_since(*start) < RATE_WINDOW);
    }
    let entry = guard.entry(id.to_owned()).or_insert((now, 0));
    if now.duration_since(entry.0) >= RATE_WINDOW {
        *entry = (now, 0);
    }
    if entry.1 >= RATE_LIMIT {
        return false;
    }
    entry.1 += 1;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_parse_and_reject_bad_shapes() {
        assert_eq!(
            parse_path("/s/abc123/abcdef0123456789"),
            Some(("abc123", "abcdef0123456789", ShareFile::Landing))
        );
        assert_eq!(
            parse_path("/s/abc123/abcdef0123456789/bundle.lumenshare"),
            Some(("abc123", "abcdef0123456789", ShareFile::Bundle))
        );
        assert_eq!(
            parse_path("/s/abc123/abcdef0123456789/manifest.json"),
            Some(("abc123", "abcdef0123456789", ShareFile::Manifest))
        );
        for bad in [
            "/s/",
            "/s/id/short",
            "/s/id/abcdef0123456789/unknown",
            "/s/../abcdef0123456789",
            "/s/id/abcdef0123456789/nested/file",
        ] {
            assert_eq!(parse_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn handler_serves_active_link_and_refuses_bad_token() -> Result<(), String> {
        let dir = crate::test_dir::TestDir::new("share-route")?;
        let inner = Inner::new(
            super::super::CompanionConfig {
                bind: "127.0.0.1:7341".into(),
                data_dir: dir.to_path_buf(),
                workspace: dir.to_path_buf(),
                insecure_http: false,
                tls_proxy: false,
            },
            "123456".into(),
        )?;
        let request = |target: &str| Request {
            method: super::super::http::Method::Get,
            target: target.to_owned(),
            headers: super::super::http::Headers::default(),
            body: Vec::new(),
        };
        let missing = match handle(
            &inner,
            "/s/nope/abcdef0123456789",
            &request("/s/nope/abcdef0123456789"),
        ) {
            Ok(_) => return Err("missing share must 404".to_owned()),
            Err(err) => err,
        };
        assert_eq!(missing.status, 404);

        let packed = lumen_share::pack(
            lumen_share::BundleKind::Artifact,
            &lumen_share::BundleMeta {
                name: "Note".into(),
                description: "notes".into(),
                creator: "lumen".into(),
                created_at: 10,
            },
            vec![lumen_share::BundleFile::new(
                "artifact/note.md",
                b"# Note\n".to_vec(),
            )],
        )
        .map_err(|err| err.to_string())?;
        let store = ShareStore::new(dir.to_path_buf());
        store
            .write_companion_bundle("id1", &packed)
            .map_err(|e| e.to_string())?;
        let token = "abcdef0123456789";
        let link = lumen_share::SharedLink {
            id: "id1".into(),
            kind: lumen_share::BundleKind::Artifact,
            name: "Note".into(),
            destination: lumen_share::DestinationKind::Companion,
            url: format!("http://127.0.0.1:7341/s/id1/{token}"),
            local_path: None,
            remote_id: String::new(),
            token: token.into(),
            created_at: 10,
            expires_at: None,
            revoked: false,
            bundle_sha256: String::new(),
            bundle_bytes: packed.bytes.len() as u64,
        };
        store.upsert(link).map_err(|e| e.to_string())?;
        let landing = handle(&inner, &format!("/s/id1/{token}"), &request(""))
            .map_err(|e| e.message.to_string())?;
        assert_eq!(landing.status, 200);
        assert!(landing.content_type.starts_with("text/html"));
        let html = String::from_utf8_lossy(&landing.body);
        assert!(html.contains("Note"));
        assert!(html.contains("lumen skills install"));
        let bundle = handle(
            &inner,
            &format!("/s/id1/{token}/bundle.lumenshare"),
            &request(""),
        )
        .map_err(|e| e.message.to_string())?;
        assert_eq!(bundle.body.as_ref(), packed.bytes.as_slice());
        assert_eq!(bundle.content_type, "application/gzip");
        let manifest = handle(
            &inner,
            &format!("/s/id1/{token}/manifest.json"),
            &request(""),
        )
        .map_err(|e| e.message.to_string())?;
        let value: serde_json::Value =
            serde_json::from_slice(&manifest.body).map_err(|e| e.to_string())?;
        assert_eq!(value.get("name").and_then(|v| v.as_str()), Some("Note"));
        let bad = match handle(&inner, "/s/id1/ffffffffffffffff", &request("")) {
            Ok(_) => return Err("bad token must 404".to_owned()),
            Err(err) => err,
        };
        assert_eq!(bad.status, 404);
        store.revoke("id1").map_err(|e| e.to_string())?;
        let revoked = match handle(&inner, &format!("/s/id1/{token}"), &request("")) {
            Ok(_) => return Err("revoked share must 404".to_owned()),
            Err(err) => err,
        };
        assert_eq!(revoked.status, 404);
        Ok(())
    }
}
