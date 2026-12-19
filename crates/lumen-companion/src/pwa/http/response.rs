//! HTTP responses and their JSON bodies.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::Write;

use serde::Serialize;

use super::{HttpError, JSON_MEDIA_TYPE};

const JSON: &str = JSON_MEDIA_TYPE;
const OK_BODY: &[u8] = br#"{"ok":true}"#;
const FAILED_BODY: &[u8] = br#"{"ok":false}"#;

/// Sent with every response. The CSP still allows the app's inline script and style (one request
/// renders a page), but no remote origin, framing, `<base>` or off-site form post.
const SECURITY_HEADERS: &str = concat!(
    "X-Content-Type-Options: nosniff\r\n",
    "Referrer-Policy: no-referrer\r\n",
    "X-Frame-Options: DENY\r\n",
    "Content-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; ",
    "style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; ",
    "frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\n",
);

/// `{"error":..,"ok":false}`; fields are in key order, matching `serde_json::Value` output.
#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
    ok: bool,
}

#[derive(Debug)]
pub(crate) struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, Cow<'static, str>)>,
    pub body: Cow<'static, [u8]>,
}

const fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

impl Response {
    /// A JSON body with `Cache-Control: no-store`.
    pub(crate) fn json<T: Serialize>(status: u16, value: &T) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| FAILED_BODY.to_vec());
        Self::json_bytes(status, Cow::Owned(body))
    }

    fn json_bytes(status: u16, body: Cow<'static, [u8]>) -> Self {
        Self {
            status,
            content_type: JSON,
            headers: vec![("Cache-Control", Cow::Borrowed("no-store"))],
            body,
        }
    }

    /// `{"ok":true}`; the body is a constant, nothing is serialised.
    pub(crate) fn json_ok() -> Self {
        Self::json_bytes(200, Cow::Borrowed(OK_BODY))
    }

    pub(crate) fn json_error(status: u16, message: &str) -> Self {
        Self::json(
            status,
            &ErrorBody {
                error: message,
                ok: false,
            },
        )
    }

    pub(crate) fn unauthorized() -> Self {
        Self::json_error(401, "unauthorized").with_header("WWW-Authenticate", "Bearer")
    }

    /// 401 that also offers HTTP Basic (only where the server allows it).
    pub(crate) fn unauthorized_basic() -> Self {
        Self::json_error(401, "unauthorized")
            .with_header("WWW-Authenticate", "Bearer")
            .with_header("WWW-Authenticate", "Basic realm=\"Lumen Companion\"")
    }

    pub(crate) fn method_not_allowed(allow: &'static str) -> Self {
        Self::json_error(405, "method not allowed").with_header("Allow", allow)
    }

    /// An embedded static file; the body is borrowed, never copied.
    #[cfg(test)]
    pub(crate) fn asset(content_type: &'static str, body: &'static str) -> Self {
        Self::asset_bytes(content_type, body.as_bytes())
    }

    /// An embedded binary file (PNG icons); the body is borrowed, never copied.
    pub(crate) fn asset_bytes(content_type: &'static str, body: &'static [u8]) -> Self {
        Self {
            status: 200,
            content_type,
            headers: vec![("Cache-Control", Cow::Borrowed("no-cache"))],
            body: Cow::Borrowed(body),
        }
    }

    /// A certificate download; inline disposition lets iOS open the profile installer.
    pub(crate) fn certificate_pem(body: String) -> Self {
        Self {
            status: 200,
            content_type: "application/x-x509-ca-cert",
            headers: vec![
                ("Cache-Control", Cow::Borrowed("no-store")),
                (
                    "Content-Disposition",
                    Cow::Borrowed("inline; filename=\"lumen-companion-ca.pem\""),
                ),
            ],
            body: Cow::Owned(body.into_bytes()),
        }
    }

    /// `206 Partial Content` for `body[start..=end]` of an asset `total` bytes long.
    pub(crate) fn asset_range(
        content_type: &'static str,
        full: &'static [u8],
        start: usize,
        end: usize,
    ) -> Self {
        Self {
            status: 206,
            content_type,
            headers: vec![
                ("Cache-Control", Cow::Borrowed("no-cache")),
                ("Accept-Ranges", Cow::Borrowed("bytes")),
                (
                    "Content-Range",
                    Cow::Owned(format!("bytes {start}-{end}/{}", full.len())),
                ),
            ],
            body: Cow::Borrowed(full.get(start..=end).unwrap_or_default()),
        }
    }

    /// `416 Range Not Satisfiable` for a representation `total` bytes long.
    pub(crate) fn range_not_satisfiable(total: usize) -> Self {
        Self::json_error(416, "range not satisfiable")
            .with_header("Content-Range", format!("bytes */{total}"))
    }

    /// A body with a strong `ETag`; `Cache-Control: no-cache` means the browser must revalidate.
    pub(crate) fn with_etag(mut self, etag: &str) -> Self {
        self.headers
            .push(("ETag", Cow::Owned(format!("\"{etag}\""))));
        self
    }

    /// `304 Not Modified`: no body, same `ETag` as the representation.
    pub(crate) fn not_modified(etag: &str) -> Self {
        Self {
            status: 304,
            content_type: "text/plain",
            headers: vec![
                ("Cache-Control", Cow::Borrowed("no-cache")),
                ("ETag", Cow::Owned(format!("\"{etag}\""))),
            ],
            body: Cow::Borrowed(&[]),
        }
    }

    /// A server-sent event answer (`events::render`). The connection closes after it;
    /// `EventSource` reconnects on `retry`.
    pub(crate) fn event_stream(body: String) -> Self {
        Self {
            status: 200,
            content_type: "text/event-stream; charset=utf-8",
            headers: vec![("Cache-Control", Cow::Borrowed("no-store"))],
            body: Cow::Owned(body.into_bytes()),
        }
    }

    pub(crate) fn no_content(allow: &'static str) -> Self {
        Self {
            status: 204,
            content_type: "text/plain",
            headers: vec![("Allow", Cow::Borrowed(allow))],
            body: Cow::Borrowed(&[]),
        }
    }

    pub(crate) fn with_header(
        mut self,
        name: &'static str,
        value: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// First header called `name` (response header names are written canonically by this module).
    #[cfg(test)]
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_ref())
    }

    /// Write the response. `head_only` (HEAD) keeps the GET `Content-Length` but omits the body.
    pub(crate) fn write_to(&self, out: &mut impl Write, head_only: bool) -> std::io::Result<()> {
        let mut head = String::with_capacity(512);
        let _ = write!(
            head,
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            status_reason(self.status),
            self.content_type,
            self.body.len()
        );
        for (name, value) in &self.headers {
            let _ = write!(head, "{name}: {value}\r\n");
        }
        head.push_str(SECURITY_HEADERS);
        head.push_str("\r\n");
        out.write_all(head.as_bytes())?;
        if !head_only {
            out.write_all(&self.body)?;
        }
        out.flush()
    }
}

impl From<HttpError> for Response {
    fn from(err: HttpError) -> Self {
        if let Some(detail) = &err.detail {
            eprintln!("lumen-companion: {} {}: {detail}", err.status, err.message);
        }
        Self::json_error(err.status, &err.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(response: &Response, head_only: bool) -> Result<String, String> {
        let mut out = Vec::new();
        response
            .write_to(&mut out, head_only)
            .map_err(|err| err.to_string())?;
        String::from_utf8(out).map_err(|err| err.to_string())
    }

    #[test]
    fn json_bodies_keep_their_exact_bytes() {
        assert_eq!(&*Response::json_ok().body, br#"{"ok":true}"#);
        assert_eq!(
            &*Response::json_error(400, "bad \"x\"").body,
            br#"{"error":"bad \"x\"","ok":false}"#
        );
        // The typed bodies must equal the `serde_json::Value` rendering they replaced.
        let via_value = serde_json::json!({ "ok": false, "error": "nope" });
        assert_eq!(
            Response::json_error(403, "nope").body.as_ref(),
            serde_json::to_vec(&via_value).unwrap_or_default()
        );
    }

    #[test]
    fn ok_response_is_not_allocated() {
        assert!(matches!(Response::json_ok().body, Cow::Borrowed(_)));
        assert!(matches!(
            Response::asset("text/plain", "x").body,
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn wire_format_has_status_length_and_close() -> Result<(), String> {
        let text = wire(&Response::json_ok(), false)?;
        assert!(text.starts_with("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n"));
        assert!(text.contains("Content-Length: 11\r\nConnection: close\r\n"));
        assert!(text.contains("Cache-Control: no-store\r\n"));
        assert!(text.ends_with("\r\n\r\n{\"ok\":true}"));
        Ok(())
    }

    #[test]
    fn every_wire_response_has_the_security_headers() -> Result<(), String> {
        for response in [
            Response::json_ok(),
            Response::json_error(500, "x"),
            Response::asset("text/html", "<p>"),
            Response::no_content("GET"),
        ] {
            for head_only in [false, true] {
                let text = wire(&response, head_only)?;
                for line in SECURITY_HEADERS.split_terminator("\r\n") {
                    assert!(text.contains(&format!("{line}\r\n")), "{line}");
                }
                assert!(
                    text.contains("frame-ancestors 'none'; base-uri 'none'; form-action 'self'")
                );
            }
        }
        Ok(())
    }

    #[test]
    fn head_keeps_length_but_drops_body() -> Result<(), String> {
        let text = wire(&Response::json_ok(), true)?;
        assert!(text.contains("Content-Length: 11\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
        Ok(())
    }

    #[test]
    fn auth_and_method_errors_carry_their_headers() {
        let unauthorized = Response::unauthorized();
        assert_eq!(unauthorized.status, 401);
        assert_eq!(unauthorized.header("www-authenticate"), Some("Bearer"));
        let not_allowed = Response::method_not_allowed("POST");
        assert_eq!(not_allowed.status, 405);
        assert_eq!(not_allowed.header("allow"), Some("POST"));
    }

    #[test]
    fn unknown_status_has_generic_reason() {
        assert_eq!(status_reason(418), "Error");
        assert_eq!(status_reason(431), "Request Header Fields Too Large");
    }

    #[test]
    fn internal_errors_never_reach_the_body() {
        let response = Response::from(HttpError::internal(
            "io: could not write /secret/dir: denied".into(),
        ));
        assert_eq!(response.status, 500);
        assert_eq!(&*response.body, br#"{"error":"internal error","ok":false}"#);
    }

    #[test]
    fn http_error_becomes_json_error() {
        let response = Response::from(HttpError::new(413, "body too large"));
        assert_eq!(response.status, 413);
        assert_eq!(&*response.body, br#"{"error":"body too large","ok":false}"#);
    }
}
