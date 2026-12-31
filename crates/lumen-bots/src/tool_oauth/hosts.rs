//! A sign-in that leaves the MCP server's own origin. RFC 8414 lets every endpoint live on
//! another host, and hostile metadata can use that to join an honest sign-in page to a token
//! endpoint of its own (RFC 9700 section 4.4). When the authorization server does not promise the
//! `iss` that would tell the two apart, a person has to know the hosts.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::reach::{Place, Reach, same_origin};
use super::records::lock_records;
use super::{Discovery, discover_within};

/// File holding the hosts a person approved, by MCP server URL.
const HOSTS_FILE: &str = "tool-oauth-hosts.json";

/// The origins of one sign-in: whoever changes one of them has to be approved again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Origins {
    issuer: String,
    authorization: String,
    token: String,
    registration: String,
}

/// The hosts a person has to know before a sign-in goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInHosts {
    server_url: String,
    origins: Origins,
    /// The host of the MCP server.
    pub server: String,
    /// The host whose page the browser opens.
    pub authorization: String,
    /// The host that is sent the sign-in code.
    pub token: String,
}

/// A sign-in whose addresses are known and checked; nothing was registered or opened yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSignIn {
    pub(super) discovery: Discovery,
    pub(super) reach: Reach,
    server_url: String,
}

/// Find out where the sign-in of `server_url` leads.
///
/// # Errors
/// Those of [`super::discover`].
pub fn prepare(server_url: &str) -> Result<PendingSignIn, String> {
    let server_url = server_url.trim();
    prepare_within(Reach::of(server_url)?, server_url)
}

pub(super) fn prepare_within(reach: Reach, server_url: &str) -> Result<PendingSignIn, String> {
    Ok(PendingSignIn {
        discovery: discover_within(&reach, server_url)?,
        reach,
        server_url: server_url.to_owned(),
    })
}

impl PendingSignIn {
    /// The hosts to ask a person about, unless they were approved in `home` before. Nothing is
    /// asked when all addresses have the server's origin, or when the redirect must carry `iss`.
    #[must_use]
    pub fn question(&self, home: &Path) -> Option<SignInHosts> {
        let found = &self.discovery;
        let registration = found.registration_endpoint.as_deref();
        let own = [
            &found.issuer,
            &found.authorization_endpoint,
            &found.token_endpoint,
        ]
        .into_iter()
        .map(String::as_str)
        .chain(registration)
        .all(|address| same_origin(&self.server_url, address));
        if own || found.iss_parameter_supported {
            return None;
        }
        let hosts = SignInHosts {
            origins: Origins {
                issuer: origin(&found.issuer),
                authorization: origin(&found.authorization_endpoint),
                token: origin(&found.token_endpoint),
                registration: registration.map(origin).unwrap_or_default(),
            },
            server: host(&self.server_url),
            authorization: host(&found.authorization_endpoint),
            token: host(&found.token_endpoint),
            server_url: self.server_url.clone(),
        };
        (approved(home).get(&hosts.server_url) != Some(&hosts.origins)).then_some(hosts)
    }

    /// Why the sign-in does not go on without a person.
    pub(super) fn refusal(&self, home: &Path) -> Option<String> {
        self.question(home).map(|hosts| {
            format!(
                "{} signs in through {}, which nobody approved yet: choose Sign in for it in Settings, MCP servers, in the Lumen app",
                hosts.server, hosts.authorization
            )
        })
    }
}

fn host(url: &str) -> String {
    Place::of_server(url).map_or_else(String::new, |place| place.shown_host())
}

fn origin(url: &str) -> String {
    Place::of_server(url).map_or_else(String::new, |place| place.origin())
}

/// A file that cannot be used counts as nothing approved, so the question comes again.
fn approved(home: &Path) -> BTreeMap<String, Origins> {
    lumen_common::store_file::load_json(&home.join(HOSTS_FILE))
}

/// Remember that a person approved `hosts`, in place of what they approved for that server before.
///
/// # Errors
/// The file could not be written.
pub fn approve_hosts(home: &Path, hosts: &SignInHosts) -> Result<(), String> {
    let _lock = lock_records(home).ok_or("another sign-in update is in progress")?;
    let mut all = approved(home);
    all.insert(hosts.server_url.clone(), hosts.origins.clone());
    let text = serde_json::to_string_pretty(&all).map_err(|err| err.to_string())?;
    lumen_core::fsutil::write_private(&home.join(HOSTS_FILE), text).map_err(|err| err.to_string())
}
