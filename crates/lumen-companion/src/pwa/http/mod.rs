//! Minimal HTTP/1.1 plumbing: bounded request parsing, response writing, URL decoding.

mod request;
mod response;
pub(crate) mod url;

use std::borrow::Cow;

#[cfg(test)]
pub(crate) use request::read_request_within;
pub(crate) use request::{Header, Headers, HttpIo, Method, Request, read_request};
pub(crate) use response::Response;

/// Media type required for JSON request and response bodies.
pub(crate) const JSON_MEDIA_TYPE: &str = "application/json";
/// Error text when a request body is not JSON.
pub(crate) const CONTENT_TYPE_ERROR: &str = "content-type must be application/json";

/// An HTTP-level failure: becomes a JSON error response with `status`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HttpError {
    pub status: u16,
    pub message: Cow<'static, str>,
    /// Server-side detail (io errors, paths). Logged to stderr, never sent to the client.
    pub detail: Option<String>,
}

impl HttpError {
    pub(crate) fn new(status: u16, message: &'static str) -> Self {
        Self {
            status,
            message: Cow::Borrowed(message),
            detail: None,
        }
    }

    pub(crate) fn bad_request(message: &'static str) -> Self {
        Self::new(400, message)
    }

    /// A server-side failure (500). The client only sees a generic message; `detail` is logged.
    pub(crate) fn internal(detail: String) -> Self {
        Self {
            detail: Some(detail),
            ..Self::new(500, "internal error")
        }
    }
}
