//! A sign-in that leaves the MCP server's own address. RFC 8414 lets an authorization server and
//! its endpoints live anywhere, and hostile metadata can use that: to join an honest sign-in page
//! to a token endpoint of its own (RFC 9700 section 4.4), or to have an honest server issue a
//! token that then goes to the hostile one. No answer of a server proves that it may have the
//! token, so a person has to know the addresses.

use std::collections::BTreeMap;
use std::path::Path;

use lumen_common::guarded;
use lumen_common::visible::foreign_line;
use lumen_core::paths::SIGN_IN_HOSTS_FILE;
use serde::{Deserialize, Serialize};

use super::reach::{Place, Reach};
use super::records::{ToolOAuthRecord, lock_records};
use super::{Discovery, SHOWN_CHARS, discover_within};

/// Most bytes of the remembered answers that are read.
const MAX_HOSTS_BYTES: u64 = 1024 * 1024;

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

/// Whether `address` is the server's own. It has to be on the server's origin. There it is the
/// server's when it lies below the server's path, with the same query if the server has one:
/// another path or query of a shared host may be another tenant. An issuer without a path stands
/// for the whole host, so its addresses may be anywhere on it, but only when `host_vouches`: a
/// tenant can name that issuer too, and would get a token that is good for its neighbours.
fn is_own(server: &Place, issuer: &Place, address: &Place, host_vouches: bool) -> bool {
    let of_the_host = host_vouches
        && issuer.same_origin(server)
        && issuer.path.is_empty()
        && issuer.query.is_none();
    let below =
        address.is_below(server) && (server.query.is_none() || address.query == server.query);
    address.same_origin(server) && (of_the_host || below)
}

impl Addresses {
    fn of_record(record: &ToolOAuthRecord) -> Self {
        Self {
            issuer: record.issuer.clone(),
            authorization: record.authorization_endpoint.clone(),
            token: record.token_endpoint.clone(),
            registration: record.registration_endpoint.clone(),
        }
    }

    /// Those that are not the own ones of the server at `server_url`.
    fn outside(&self, server_url: &str, host_vouches: bool) -> Vec<(AddressRole, String)> {
        let places = Place::of_server(server_url).zip(Place::of(&self.issuer));
        [
            (AddressRole::Issuer, &self.issuer),
            (AddressRole::SignInPage, &self.authorization),
            (AddressRole::Token, &self.token),
            (AddressRole::Registration, &self.registration),
        ]
        .into_iter()
        .filter(|(_, address)| !address.is_empty())
        .filter(|(_, address)| {
            !places
                .as_ref()
                .zip(Place::of(address))
                .is_some_and(|((server, issuer), place)| {
                    is_own(server, issuer, &place, host_vouches)
                })
        })
        .map(|(role, address)| (role, address.clone()))
        .collect()
    }
}

/// Whether the token of `record` may be used: its addresses are the server's own, or a person
/// approved them in `home`. Earlier builds signed in without asking. They did not note who named
/// the issuer either; that is found out when the token is refreshed.
#[must_use]
pub fn is_approved(home: &Path, record: &ToolOAuthRecord) -> bool {
    let addresses = Addresses::of_record(record);
    let host_vouches = record.host_vouches.unwrap_or(true);
    addresses.outside(&record.server, host_vouches).is_empty()
        || approved(home).0.get(&record.server) == Some(&addresses)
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
        let outside = addresses.outside(&self.server_url, found.host_vouches);
        if outside.is_empty() || approved(home).0.get(&self.server_url) == Some(&addresses) {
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

/// What a person approved, by MCP server URL, with the bytes it was read from. A file that cannot
/// be used counts as nothing, so the question comes again.
fn approved(home: &Path) -> (BTreeMap<String, Addresses>, Option<Vec<u8>>) {
    lumen_common::store_file::load_json_seen(&home.join(SIGN_IN_HOSTS_FILE), MAX_HOSTS_BYTES)
}

/// Remember that a person approved `hosts`, in place of what they approved for that server before.
///
/// # Errors
/// The file could not be written.
pub fn approve_hosts(home: &Path, hosts: &SignInHosts) -> Result<(), String> {
    let _lock = lock_records(home).ok_or("another sign-in update is in progress")?;
    let path = home.join(SIGN_IN_HOSTS_FILE);
    let (mut all, seen) = approved(home);
    // The file is guarded during tool calls. This write is the person's, not the agent's, unless
    // the agent changed the file before.
    let sound = guarded::agrees(&path, seen.as_deref());
    all.insert(hosts.server.clone(), hosts.addresses.clone());
    let text = serde_json::to_string_pretty(&all).map_err(|err| err.to_string())?;
    guarded::write(&path, text.as_bytes(), sound, || {
        lumen_core::fsutil::write_private(&path, &text)
    })
    .map_err(|err| err.to_string())
}
