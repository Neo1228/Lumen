//! The embedded web app. The files live under `crates/lumen-companion/assets/` and are compiled
//! in with `include_str!`; each is served byte-for-byte as stored.
//!
//! `index.html` and `pair.html` keep their CSS and JS inline on purpose: one request renders the
//! page, and the service worker only has to cache `/`.

use super::http::{Header, Request, Response};

/// A static file: its media type and contents.
pub(crate) struct Asset {
    pub content_type: &'static str,
    pub body: &'static [u8],
}

impl Asset {
    pub(crate) fn response(&self) -> Response {
        Response::asset_bytes(self.content_type, self.body)
    }

    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        std::str::from_utf8(self.body).unwrap_or("")
    }

    /// Answer a `GET`: the whole file with an `ETag`, `304` when the client's copy is current,
    /// or `206`/`416` for a single `Range: bytes=` request.
    pub(crate) fn serve(&self, req: &Request) -> Response {
        let etag = etag_of(self.body);
        let quoted = format!("\"{etag}\"");
        if req
            .headers
            .first(Header::IfNoneMatch)
            .is_some_and(|given| etag_matches(given, &quoted))
        {
            return Response::not_modified(&etag);
        }
        let full = || {
            Response::asset_bytes(self.content_type, self.body)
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
                Response::asset_range(self.content_type, self.body, start, end).with_etag(&etag)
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
    body: include_bytes!("../../assets/index.html"),
};

pub(crate) const PAIR: Asset = Asset {
    content_type: "text/html; charset=utf-8",
    body: include_bytes!("../../assets/pair.html"),
};

/// The phone pages' texts in every supported language.
pub(crate) const STRINGS: Asset = Asset {
    content_type: "text/javascript; charset=utf-8",
    body: include_bytes!("../../assets/strings.js"),
};
pub(crate) const MANIFEST: Asset = Asset {
    content_type: "application/manifest+json",
    body: include_bytes!("../../assets/manifest.webmanifest"),
};

pub(crate) const SERVICE_WORKER: Asset = Asset {
    content_type: "text/javascript; charset=utf-8",
    body: include_bytes!("../../assets/sw.js"),
};

pub(crate) const ICON: Asset = Asset {
    content_type: "image/svg+xml",
    body: include_bytes!("../../assets/icon.svg"),
};

pub(crate) const ICON_192: Asset = Asset {
    content_type: "image/png",
    body: include_bytes!("../../assets/icon-192.png"),
};

pub(crate) const ICON_512: Asset = Asset {
    content_type: "image/png",
    body: include_bytes!("../../assets/icon-512.png"),
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every asset together with its file name under `assets/`.
    pub(crate) fn all() -> [(&'static str, &'static Asset); 8] {
        [
            ("strings.js", &STRINGS),
            ("index.html", &APP),
            ("pair.html", &PAIR),
            ("manifest.webmanifest", &MANIFEST),
            ("sw.js", &SERVICE_WORKER),
            ("icon.svg", &ICON),
            ("icon-192.png", &ICON_192),
            ("icon-512.png", &ICON_512),
        ]
    }

    fn text(asset: &Asset) -> Result<&str, String> {
        std::str::from_utf8(asset.body).map_err(|err| err.to_string())
    }

    /// The `key: text` tables of `strings.js`, by language.
    fn tables() -> Result<serde_json::Map<String, serde_json::Value>, String> {
        let source = text(&STRINGS)?;
        let start = source.find('{').ok_or("no table")?;
        let end = source.rfind("};").ok_or("no end")?;
        serde_json::from_str(&source[start..=end]).map_err(|err| err.to_string())
    }

    /// Every `{name}` placeholder of `text`, sorted.
    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn every_phone_text_exists_in_all_eleven_languages() -> Result<(), String> {
        let tables = tables()?;
        let mut languages: Vec<&str> = tables.keys().map(String::as_str).collect();
        languages.sort_unstable();
        assert_eq!(
            languages,
            [
                "de", "en", "es", "fr", "ja", "ko", "pt", "ru", "tr", "zh", "zh-Hant"
            ]
        );
        let english = tables["en"].as_object().ok_or("en table")?;
        for (language, table) in &tables {
            let table = table.as_object().ok_or("table")?;
            assert_eq!(table.len(), english.len(), "{language}");
            for (key, source) in english {
                let source = source.as_str().ok_or("english text")?;
                let translated = table
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| format!("{language}: {key} missing"))?;
                assert!(!translated.trim().is_empty(), "{language}: {key} empty");
                assert_eq!(
                    placeholders(translated),
                    placeholders(source),
                    "{language}: {key}"
                );
            }
        }
        // Every key the pages ask for exists.
        for page in [text(&APP)?, text(&PAIR)?] {
            for (marker, close) in [
                ("data-i18n=\"", '"'),
                ("data-i18n-placeholder=\"", '"'),
                ("data-i18n-label=\"", '"'),
                ("_t('", '\''),
            ] {
                for rest in page.split(marker).skip(1) {
                    let key = rest.split(close).next().unwrap_or_default();
                    // `_t('status.' + value)` composes the key at run time.
                    if key.ends_with(['.', '_']) {
                        assert!(
                            english.keys().any(|known| known.starts_with(key)),
                            "no key starts with {key}"
                        );
                    } else {
                        assert!(english.contains_key(key), "missing text {key}");
                    }
                }
            }
        }
        Ok(())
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
    fn embedded_bytes_equal_the_files_on_disk() -> Result<(), String> {
        for (name, asset) in all() {
            let path = format!("{}/assets/{name}", env!("CARGO_MANIFEST_DIR"));
            let on_disk = std::fs::read(&path).map_err(|err| format!("{path}: {err}"))?;
            assert_eq!(asset.body, on_disk.as_slice(), "{name}");
            assert!(!on_disk.is_empty(), "{name} is empty");
        }
        Ok(())
    }

    #[test]
    fn manifest_meets_installability_fields_and_icons() -> Result<(), String> {
        let manifest: serde_json::Value =
            serde_json::from_str(text(&MANIFEST)?).map_err(|err| err.to_string())?;
        assert_eq!(manifest["id"], "/");
        assert_eq!(manifest["start_url"], "/");
        assert_eq!(manifest["scope"], "/");
        assert_eq!(manifest["display"], "standalone");
        assert_eq!(manifest["prefer_related_applications"], false);
        assert!(
            manifest["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
        );
        assert!(
            manifest["short_name"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
        );
        let icons = manifest["icons"].as_array().ok_or("icons array")?;
        for (size, file) in [("192x192", "/icon-192.png"), ("512x512", "/icon-512.png")] {
            assert!(
                icons.iter().any(|icon| icon["sizes"] == size
                    && icon["src"] == file
                    && icon["type"] == "image/png"),
                "missing {size} PNG icon"
            );
        }
        Ok(())
    }
}
