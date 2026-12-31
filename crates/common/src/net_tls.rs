//! TLS for every outgoing HTTPS and `wss://` connection: rustls with the aws-lc-rs provider,
//! TLS 1.3 with 1.2 still allowed, and certificates judged by the trust settings of the system,
//! so a certificate the computer trusts (a company proxy, an internal model server) is accepted.
//!
//! `ureq` agents are built with [`agent`] or [`agent_with_resolver`], from a config that went
//! through [`crate::net_proxy::apply`] or [`crate::net_proxy::direct`]; both set [`tls_config`].
//! An agent that skips them has no roots to judge with and refuses every certificate.

use std::sync::{Arc, LazyLock};

use rustls::ClientConfig;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls_platform_verifier::Verifier;
use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector};

/// The one crypto provider of the program. It offers a post-quantum key exchange first.
static PROVIDER: LazyLock<Arc<CryptoProvider>> =
    LazyLock::new(|| Arc::new(aws_lc_rs::default_provider()));

/// The words a refusal starts with; [`refused_host`] reads them back.
const REFUSED: &str = "refused the TLS certificate of ";

#[must_use]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::clone(&PROVIDER)
}

/// TLS settings of a `ureq` agent.
#[must_use]
pub fn tls_config() -> TlsConfig {
    TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider())
        .build()
}

/// TLS settings for a socket the caller drives with rustls itself.
///
/// # Errors
///
/// When the trust settings of the system cannot be read.
pub fn client_config() -> Result<ClientConfig, rustls::Error> {
    client_config_with(Verifier::new(provider())?)
}

fn client_config_with(verifier: Verifier) -> Result<ClientConfig, rustls::Error> {
    Ok(ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth())
}

/// An agent whose certificate failures name the server and say who decides.
#[must_use]
pub fn agent(config: Config) -> ureq::Agent {
    agent_with_resolver(config, DefaultResolver::default())
}

/// [`agent`] with a caller's resolver, for connections pinned to checked addresses.
#[must_use]
pub fn agent_with_resolver(config: Config, resolver: impl Resolver) -> ureq::Agent {
    ureq::Agent::with_parts(config, NamedRefusals::default(), resolver)
}

/// The sentence for a certificate of `host` that was not accepted.
#[must_use]
pub fn refusal(host: &str, cause: &dyn std::fmt::Display) -> String {
    format!("{REFUSED}{host} ({cause}). The system's certificate trust decides what is accepted.")
}

/// The server named by a [`refusal`] somewhere in `text`.
#[must_use]
pub fn refused_host(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once(REFUSED)?;
    rest.split_once(" (").map(|(host, _)| host)
}

/// The certificate error inside an I/O error of a rustls handshake.
#[must_use]
pub fn certificate_error(error: &std::io::Error) -> Option<&rustls::Error> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        .filter(|inner| matches!(inner, rustls::Error::InvalidCertificate(_)))
}

#[derive(Debug, Default)]
struct NamedRefusals(DefaultConnector);

impl Connector for NamedRefusals {
    type Out = <DefaultConnector as Connector>::Out;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        self.0.connect(details, chained).map_err(|error| {
            let ureq::Error::Io(io) = &error else {
                return error;
            };
            let Some(cause) = certificate_error(io) else {
                return error;
            };
            let message = refusal(details.uri.host().unwrap_or_default(), cause);
            ureq::Error::Io(std::io::Error::new(io.kind(), message))
        })
    }
}

#[cfg(test)]
#[path = "net_tls_tests.rs"]
mod tests;
