//! Shared HTTP plumbing: one agent builder/runner for forge clients and update checks.

use std::time::Duration;

use crate::error::IntegrationsError;

/// Build an agent with the given global and connect timeouts.
pub(crate) fn agent(global: Duration, connect: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .build(),
            )
            .http_status_as_error(false)
            .timeout_global(Some(global))
            .timeout_connect(Some(connect))
            .build(),
    )
}

/// Upper bound for any hosted HTTP response body (1 MiB).
pub(crate) const BODY_CAP: u64 = 1024 * 1024;

/// Read a response body as text, capped at [`BODY_CAP`].
pub(crate) fn read_text(
    resp: &mut ureq::http::Response<ureq::Body>,
) -> Result<String, ureq::Error> {
    resp.body_mut()
        .with_config()
        .limit(BODY_CAP)
        .read_to_string()
}

/// Resolve a request into its status and bounded body text.
pub(crate) fn finish(
    service: &str,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, String), IntegrationsError> {
    let mut response = response
        .map_err(|err| IntegrationsError::Http(format!("{service} request failed: {err}")))?;
    let status = response.status().as_u16();
    let text = read_text(&mut response)
        .map_err(|err| IntegrationsError::Http(format!("failed to read response body: {err}")))?;
    Ok((status, text))
}

/// Whether a status code is in the 2xx range.
pub(crate) fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}
