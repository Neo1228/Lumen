//! A sign-in that leaves the MCP server's own address. RFC 8414 lets an authorization server and
//! its endpoints live anywhere, and hostile metadata can use that: to join an honest sign-in page
//! to a token endpoint of its own (RFC 9700 section 4.4), or to have an honest server issue a
//! token that then goes to the hostile one. No answer of a server proves that it may have the
//! token, so a person has to know the addresses.

use std::collections::BTreeMap;
use std::path::Path;

use lumen_common::visible::foreign_line;
use lumen_core::paths::SIGN_IN_HOSTS_FILE;
use serde::{Deserialize, Serialize};

use super::reach::{Place, Reach};
use super::records::lock_records;
use super::{Discovery, SHOWN_CHARS, discover_within};

/// The addresses of one sign-in, whole: when one of them changes, it has to be approved again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Addresses {
    issuer: String,
    authorization: String,
    token: String,
    registration: String,
}

/// What an address does in a sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressRole {
    /// Names the authorization server.
    Issuer,
    /// The page the browser opens.
    SignInPage,
    /// Is sent the sign-in code and answers with the token.
    Token,
    /// Gives Lumen its client id.
    Registration,
}

/// The addresses a person has to know before a sign-in goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInHosts {
    addresses: Addresses,
    /// The address of the MCP server, which will get the access token.
    pub server: String,
    /// Every address that is not the server's own, with what it is for.
    pub outside: Vec<(AddressRole, String)>,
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

/// Whether `address` is the server's own: on its origin, and either below the server's path or
/// of an issuer that stands for the whole host. The metadata of such an issuer is at the root of
/// the host, while an issuer with a path may be another tenant of a shared host.
fn is_own(server: &Place, issuer: &Place, address: &Place) -> bool {
    let of_the_host =
        issuer.same_origin(server) && issuer.path.is_empty() && issuer.query.is_none();
    address.same_origin(server) && (of_the_host || address.is_below(server))
}

impl PendingSignIn {
    /// The addresses to ask a person about, unless they were approved in `home` before. Nothing
    /// is asked when all of them are the server's own. A promised `iss` changes nothing here: it
    /// proves who sent the code, not who may have the token.
    #[must_use]
    pub fn question(&self, home: &Path) -> Option<SignInHosts> {
        let found = &self.discovery;
        let addresses = Addresses {
            issuer: found.issuer.clone(),
            authorization: found.authorization_endpoint.clone(),
            token: found.token_endpoint.clone(),
            registration: found.registration_endpoint.clone().unwrap_or_default(),
        };
        let places = Place::of_server(&self.server_url).zip(Place::of(&found.issuer));
        let outside: Vec<_> = [
            (AddressRole::Issuer, &addresses.issuer),
            (AddressRole::SignInPage, &addresses.authorization),
            (AddressRole::Token, &addresses.token),
            (AddressRole::Registration, &addresses.registration),
        ]
        .into_iter()
        .filter(|(_, address)| !address.is_empty())
        .filter(|(_, address)| {
            !places
                .as_ref()
                .zip(Place::of(address))
                .is_some_and(|((server, issuer), place)| is_own(server, issuer, &place))
        })
        .map(|(role, address)| (role, address.clone()))
        .collect();
        if outside.is_empty() || approved(home).get(&self.server_url) == Some(&addresses) {
            return None;
        }
        Some(SignInHosts {
            addresses,
            server: self.server_url.clone(),
            outside,
        })
    }

    /// Why the sign-in does not go on without a person.
    pub(super) fn refusal(&self, home: &Path) -> Option<String> {
        let hosts = self.question(home)?;
        let (_, address) = hosts.outside.first()?;
        Some(format!(
            "{} signs in through {}, which nobody approved yet: choose Sign in for it in Settings, MCP servers, in the Lumen app",
            foreign_line(&hosts.server, SHOWN_CHARS),
            foreign_line(address, SHOWN_CHARS)
        ))
    }
}

/// What a person approved, by MCP server URL. A file that cannot be used counts as nothing, so
/// the question comes again.
fn approved(home: &Path) -> BTreeMap<String, Addresses> {
    lumen_common::store_file::load_json(&home.join(SIGN_IN_HOSTS_FILE))
}

/// Remember that a person approved `hosts`, in place of what they approved for that server before.
///
/// # Errors
/// The file could not be written.
pub fn approve_hosts(home: &Path, hosts: &SignInHosts) -> Result<(), String> {
    let _lock = lock_records(home).ok_or("another sign-in update is in progress")?;
    let (mut all, seen): (BTreeMap<String, Addresses>, _) =
        lumen_common::store_file::load_json_seen(&home.join(SIGN_IN_HOSTS_FILE), 1024 * 1024);
    let sound =
        lumen_common::guarded::agrees(&home.join(SIGN_IN_HOSTS_FILE), seen.as_deref());
    all.insert(hosts.server.clone(), hosts.addresses.clone());
    let text = serde_json::to_string_pretty(&all).map_err(|err| err.to_string())?;
    let path = home.join(SIGN_IN_HOSTS_FILE);
    // The file is guarded during tool calls: this write is the person's, not the agent's.
    lumen_common::guarded::write(&path, text.as_bytes(), sound, || {
        lumen_core::fsutil::write_private(&path, &text)
    })
    .map_err(|err| err.to_string())
}
