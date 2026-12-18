//! The embedded web app. The files live under `crates/lumen-companion/assets/` and are compiled
//! in with `include_str!`; each is served byte-for-byte as stored.
//!
//! `index.html` and `pair.html` keep their CSS and JS inline on purpose: one request renders the
//! page, and the service worker only has to cache `/`.

use super::http::{Header, Request, Response};

/// A static file: its media type and contents.
pub(crate) struct Asset {
    pub content_type: &'static str,
    pub body: &'static str,
}

impl Asset {
    pub(crate) fn response(&self) -> Response {
        Response::asset(self.content_type, self.body)
    }

    /// Answer a `GET`: the whole file with an `ETag`, `304` when the client's copy is current,
    /// or `206`/`416` for a single `Range: bytes=` request.
    pub(crate) fn serve(&self, req: &Request) -> Response {
        let etag = etag_of(self.body.as_bytes());
        let quoted = format!("\"{etag}\"");
        if req
            .headers
            .first(Header::IfNoneMatch)
            .is_some_and(|given| etag_matches(given, &quoted))
        {
            return Response::not_modified(&etag);
        }
        let full = || {
            Response::asset(self.content_type, self.body)
                .with_etag(&etag)
                .with_header("Accept-Ranges", "bytes")
        };
        // `If-Range` with a stale validator means "send everything".
        let range_valid = req
            .headers
            .first(Header::IfRange)
            .is_none_or(|given| given.trim() == quoted);
        let Some(spec) = req.headers.first(Header::Range).filter(|_| range_valid) else {
            return full();
        };
        match parse_range(spec, self.body.len()) {
            RangeSpec::Ignore => full(),
            RangeSpec::Unsatisfiable => Response::range_not_satisfiable(self.body.len()),
            RangeSpec::Bytes(start, end) => {
                Response::asset_range(self.content_type, self.body.as_bytes(), start, end)
                    .with_etag(&etag)
            }
        }
    }
}

/// What a `Range` header asks of a body.
#[derive(Debug, PartialEq, Eq)]
enum RangeSpec {
    /// Not a single `bytes` range this server understands: answer with the whole file.
    Ignore,
    Unsatisfiable,
    /// Inclusive byte offsets inside the body.
    Bytes(usize, usize),
}

/// `bytes=a-b`, `bytes=a-` or `bytes=-n` against a body of `len` bytes. Several ranges and other
/// units are ignored (RFC 9110 lets a server answer 200).
fn parse_range(spec: &str, len: usize) -> RangeSpec {
    let Some(ranges) = spec.trim().strip_prefix("bytes=") else {
        return RangeSpec::Ignore;
    };
    if ranges.contains(',') {
        return RangeSpec::Ignore;
    }
    let Some((first, last)) = ranges.trim().split_once('-') else {
        return RangeSpec::Ignore;
    };
    let (first, last) = (first.trim(), last.trim());
    let number = |text: &str| text.parse::<usize>().ok();
    if first.is_empty() {
        // Suffix: the last `n` bytes.
        return match number(last) {
            None => RangeSpec::Ignore,
            Some(0) => RangeSpec::Unsatisfiable,
            Some(_) if len == 0 => RangeSpec::Unsatisfiable,
            Some(n) => RangeSpec::Bytes(len.saturating_sub(n), len - 1),
        };
    }
    let Some(start) = number(first) else {
        return RangeSpec::Ignore;
    };
    let end = if last.is_empty() {
        len.saturating_sub(1)
    } else {
        match number(last) {
            Some(end) => end.min(len.saturating_sub(1)),
            None => return RangeSpec::Ignore,
        }
    };
    if start >= len {
        return RangeSpec::Unsatisfiable;
    }
    if last.is_empty() || number(last).is_some_and(|end| end >= start) {
        RangeSpec::Bytes(start, end)
    } else {
        // `a-b` with b < a is syntactically invalid: ignore the header.
        RangeSpec::Ignore
    }
}

/// Strong validator: 64-bit FNV-1a of the bytes, in hex. Deterministic across runs and builds.
fn etag_of(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// `If-None-Match` is `*` or a comma list of (possibly weak) validators; weak comparison applies.
fn etag_matches(header: &str, quoted: &str) -> bool {
    header.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == quoted
    })
}

pub(crate) const APP: Asset = Asset {
    content_type: "text/html; charset=utf-8",
    body: include_str!("../../assets/index.html"),
};

pub(crate) const PAIR: Asset = Asset {
    content_type: "text/html; charset=utf-8",
    body: include_str!("../../assets/pair.html"),
};

pub(crate) const MANIFEST: Asset = Asset {
    content_type: "application/manifest+json",
    body: include_str!("../../assets/manifest.webmanifest"),
};

pub(crate) const SERVICE_WORKER: Asset = Asset {
    content_type: "text/javascript; charset=utf-8",
    body: include_str!("../../assets/sw.js"),
};

pub(crate) const ICON: Asset = Asset {
    content_type: "image/svg+xml",
    body: include_str!("../../assets/icon.svg"),
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every asset together with its file name under `assets/`.
    pub(crate) fn all() -> [(&'static str, &'static Asset); 5] {
        [
            ("index.html", &APP),
            ("pair.html", &PAIR),
            ("manifest.webmanifest", &MANIFEST),
            ("sw.js", &SERVICE_WORKER),
            ("icon.svg", &ICON),
        ]
    }

    #[test]
    fn ranges_parse_per_rfc_9110() {
        use RangeSpec::{Bytes, Ignore, Unsatisfiable};
        for (spec, expected) in [
            ("bytes=0-4", Bytes(0, 4)),
            ("bytes=5-", Bytes(5, 9)),
            ("bytes=-3", Bytes(7, 9)),
            ("bytes=-30", Bytes(0, 9)),
            ("bytes=2-99", Bytes(2, 9)),
            ("bytes=10-", Unsatisfiable),
            ("bytes=-0", Unsatisfiable),
            ("bytes=0-1,4-5", Ignore),
            ("items=0-1", Ignore),
            ("bytes=5-2", Ignore),
            ("bytes=a-b", Ignore),
            ("bytes=", Ignore),
        ] {
            assert_eq!(parse_range(spec, 10), expected, "{spec}");
        }
        assert_eq!(parse_range("bytes=-1", 0), Unsatisfiable);
    }

    #[test]
    fn etags_are_stable_and_compare_weakly() {
        assert_eq!(etag_of(b""), "cbf29ce484222325");
        assert_ne!(etag_of(b"a"), etag_of(b"b"));
        assert!(etag_matches("W/\"x\", \"y\"", "\"y\""));
        assert!(etag_matches("*", "\"y\""));
        assert!(!etag_matches("\"z\"", "\"y\""));
    }

    #[test]
    fn embedded_bytes_equal_the_files_on_disk() -> Result<(), String> {
        for (name, asset) in all() {
            let path = format!("{}/assets/{name}", env!("CARGO_MANIFEST_DIR"));
            let on_disk = std::fs::read(&path).map_err(|err| format!("{path}: {err}"))?;
            assert_eq!(asset.body.as_bytes(), on_disk.as_slice(), "{name}");
            assert!(!on_disk.is_empty(), "{name} is empty");
        }
        Ok(())
    }

    #[test]
    fn phone_layout_rules_stay_in_the_pages() {
        // Seen at 390px in headless Chromium: the pair card ran edge to edge without border-box,
        // and an unbreakable transcript line made the whole page 1586px wide.
        assert!(PAIR.body.contains("*{box-sizing:border-box}"));
        assert!(APP.body.contains("overflow-wrap:anywhere"));
        assert!(APP.body.contains(".card{min-width:0;"));
    }

    #[test]
    fn app_page_wires_up_the_pwa() {
        assert!(
            APP.body
                .contains(r#"<link rel="manifest" href="/manifest.webmanifest">"#)
        );
        assert!(
            APP.body
                .contains("navigator.serviceWorker.register('/sw.js')")
        );
        assert!(APP.body.contains(r#"<meta name="viewport""#));
    }

    #[test]
    fn service_worker_caches_only_public_routes_and_skips_api() {
        assert!(
            SERVICE_WORKER
                .body
                .contains("['/', '/manifest.webmanifest', '/icon.svg']")
        );
        assert!(
            SERVICE_WORKER
                .body
                .contains("url.pathname.startsWith('/api/')")
        );
        assert!(
            SERVICE_WORKER
                .body
                .contains("url.pathname.startsWith('/pair')")
        );
    }

    #[test]
    fn manifest_is_valid_json_pointing_at_served_icon() -> Result<(), String> {
        let manifest: serde_json::Value =
            serde_json::from_str(MANIFEST.body).map_err(|err| err.to_string())?;
        assert_eq!(manifest["start_url"], "/");
        assert_eq!(manifest["icons"][0]["src"], "/icon.svg");
        Ok(())
    }
}
