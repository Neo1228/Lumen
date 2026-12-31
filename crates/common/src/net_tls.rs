//! TLS for every outgoing HTTPS and `wss://` connection: rustls with the aws-lc-rs provider,
//! TLS 1.3 with 1.2 still allowed, and certificates judged by the trust settings of the system,
//! so a certificate the computer trusts (a company proxy, an internal model server) is accepted.
//! On Linux and BSD, `SSL_CERT_FILE` and `SSL_CERT_DIR` replace that store (see
//! [`crate::net_trust`]).
//!
//! `ureq` agents are built with [`agent`] or [`agent_with_resolver`], from a config that went
//! through [`crate::net_proxy::apply`] or [`crate::net_proxy::direct`], which set [`tls_config`].
//! `clippy.toml` disallows the other constructors: an agent built without this setup has no
//! crypto provider or roots, so its `https://` requests fail, while its plain `http://` requests
//! work and ignore the proxy setting.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::{ClientConfig, NamedGroup, RootCertStore};
use rustls_platform_verifier::Verifier;
use ureq::config::Config;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector};

use crate::net_trust::{self, CertOverride};

/// The one crypto provider of the program. It offers a post-quantum key exchange first.
static PROVIDER: LazyLock<Arc<CryptoProvider>> =
    LazyLock::new(|| Arc::new(aws_lc_rs::default_provider()));
/// [`PROVIDER`] without the post-quantum group, for networks that drop the larger first message.
static CLASSICAL: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
    let mut provider = aws_lc_rs::default_provider();
    provider
        .kx_groups
        .retain(|group| group.name() != NamedGroup::X25519MLKEM768);
    Arc::new(provider)
});
static WITHOUT_POST_QUANTUM: AtomicBool = AtomicBool::new(false);

/// The words a refusal starts with; [`refused_host`] reads them back.
const REFUSED: &str = "refused the TLS certificate of ";
/// Longest certificate detail a message repeats.
const CAUSE_CHARS: usize = 200;

#[must_use]
pub fn provider() -> Arc<CryptoProvider> {
    provider_for(!WITHOUT_POST_QUANTUM.load(Ordering::Relaxed))
}

fn provider_for(post_quantum: bool) -> Arc<CryptoProvider> {
    Arc::clone(if post_quantum { &PROVIDER } else { &CLASSICAL })
}

/// Offer the post-quantum key exchange (the default) or leave it out of every later connection.
pub fn set_post_quantum(offered: bool) {
    WITHOUT_POST_QUANTUM.store(!offered, Ordering::Relaxed);
}

/// TLS settings of a `ureq` agent.
#[must_use]
pub fn tls_config() -> TlsConfig {
    tls_config_for(net_trust::cert_override().as_ref(), provider())
}

fn tls_config_for(replaced: Option<&CertOverride>, provider: Arc<CryptoProvider>) -> TlsConfig {
    let roots = match replaced {
        None => RootCerts::PlatformVerifier,
        Some(replaced) => RootCerts::from(
            replaced
                .load()
                .iter()
                .map(|der| Certificate::from_der(der).to_owned()),
        ),
    };
    TlsConfig::builder()
        .root_certs(roots)
        .unversioned_rustls_crypto_provider(provider)
        .build()
}

/// TLS settings for a socket the caller drives with rustls itself.
///
/// # Errors
///
/// When the trust settings of the system cannot be read.
pub fn client_config() -> Result<ClientConfig, rustls::Error> {
    match net_trust::cert_override() {
        None => client_config_with(Verifier::new(provider())?),
        Some(replaced) => {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(replaced.load().into_iter().map(Into::into));
            Ok(ClientConfig::builder_with_provider(provider())
                .with_safe_default_protocol_versions()?
                .with_root_certificates(roots)
                .with_no_client_auth())
        }
    }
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
    #[expect(
        clippy::disallowed_methods,
        reason = "the one constructor every agent goes through"
    )]
    ureq::Agent::with_parts(config, NamedRefusals::default(), resolver)
}

/// A certificate that was not accepted. Retrying cannot change the answer.
#[derive(Debug)]
pub struct Refused {
    host: String,
    cause: String,
}

impl Refused {
    #[must_use]
    pub fn new(host: &str, cause: &dyn std::fmt::Display) -> Self {
        Self {
            host: one_line(host),
            cause: one_line(&cause.to_string()),
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { host, cause } = self;
        write!(
            f,
            "{REFUSED}{host} ({cause}). The system's certificate trust decides what is accepted."
        )
    }
}

impl std::error::Error for Refused {}

/// Certificate text comes from the server: no control or direction characters, bounded length.
fn one_line(text: &str) -> String {
    let hidden = |ch: char| {
        ch.is_control()
            || matches!(ch, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut chars = text.chars().map(|ch| if hidden(ch) { ' ' } else { ch });
    let mut line: String = chars.by_ref().take(CAUSE_CHARS).collect();
    if chars.next().is_some() {
        line.push_str("...");
    }
    line
}

/// The server named by a [`Refused`] message somewhere in `text`.
#[must_use]
pub fn refused_host(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once(REFUSED)?;
    let (host, _) = rest.split_once(" (")?;
    let valid = |ch: char| ch.is_alphanumeric() || ".-_:[]%".contains(ch);
    (!host.is_empty() && host.chars().all(valid)).then_some(host)
}

/// Whether an I/O error of a `ureq` request is a refused certificate.
#[must_use]
pub fn is_refusal(error: &std::io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Refused>())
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
        let proxy = details.config.proxy();
        if proxy.is_some_and(|proxy| {
            crate::net_proxy::is_unusable(proxy) && !proxy.is_no_proxy(details.uri)
        }) {
            return Err(ureq::Error::InvalidProxyUrl);
        }
        self.0.connect(details, chained).map_err(|error| {
            let ureq::Error::Io(io) = &error else {
                return error;
            };
            let Some(cause) = certificate_error(io) else {
                return error;
            };
            let refused = Refused::new(details.uri.host().unwrap_or_default(), cause);
            ureq::Error::Io(std::io::Error::new(io.kind(), refused))
        })
    }
}

#[cfg(test)]
#[path = "net_tls_tests.rs"]
mod tests;
