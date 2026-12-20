//! Request routing: target validation, CSRF, method and authentication policy per route.

use std::borrow::Cow;

use super::api;
use super::assets;
use super::auth::{authenticate, handle_pair, handle_pair_page, same_origin_ok};
use super::http::url::percent_decode;
use super::http::{HttpError, Method, Request, Response};
use super::inner::Inner;

/// Who may call a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Public,
    PairedDevice,
}

/// Every endpoint the server knows. Paths resolve to a variant once; method and auth policy
/// then live in one table ([`Route::policy`]) instead of being repeated per handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route<'a> {
    App,
    Manifest,
    ServiceWorker,
    Icon,
    Icon192,
    Icon512,
    TlsInfo,
    CaCert,
    Pair,
    PairSubmit,
    State,
    Transcript,
    Events,
    Devices,
    Reply,
    Approval,
    OpenSession,
    RevokeDevice,
    Logout,
    /// `/api/devices/<id>`; the id is validated by the router.
    Device(&'a str),
    /// Unlisted share link `/s/<id>/<token>[/file]`; token-gated, no pairing.
    Share(&'a str),
    /// Bot webhook `/api/bots/webhooks/<bot>/<hook>`; HMAC-gated, no pairing.
    BotWebhook(&'a str, &'a str),
}

impl<'a> Route<'a> {
    fn resolve(path: &'a str) -> Option<Self> {
        Some(match path {
            "/" => Self::App,
            "/manifest.webmanifest" => Self::Manifest,
            "/sw.js" => Self::ServiceWorker,
            "/icon.svg" => Self::Icon,
            "/icon-192.png" => Self::Icon192,
            "/icon-512.png" => Self::Icon512,
            "/api/tls" => Self::TlsInfo,
            "/tls/ca.pem" => Self::CaCert,
            "/pair" => Self::Pair,
            "/api/pair" => Self::PairSubmit,
            "/api/state" => Self::State,
            "/api/transcript" => Self::Transcript,
            "/api/events" => Self::Events,
            "/api/devices" => Self::Devices,
            "/api/reply" => Self::Reply,
            "/api/approval" => Self::Approval,
            "/api/open" => Self::OpenSession,
            "/api/devices/revoke" => Self::RevokeDevice,
            "/api/logout" => Self::Logout,
            _ if path.starts_with("/s/") => Self::Share(path),
            _ if let Some(rest) = path.strip_prefix("/api/bots/webhooks/") => {
                let (bot, hook) = rest.split_once('/')?;
                if bot.is_empty() || hook.is_empty() || hook.contains('/') {
                    return None;
                }
                Self::BotWebhook(bot, hook)
            }
            _ => Self::Device(path.strip_prefix("/api/devices/")?),
        })
    }

    /// The single method the route accepts and who may call it.
    fn policy(self) -> (Method, Access) {
        match self {
            Self::App
            | Self::Manifest
            | Self::ServiceWorker
            | Self::Icon
            | Self::Icon192
            | Self::Icon512
            | Self::TlsInfo
            | Self::CaCert
            | Self::Pair => (Method::Get, Access::Public),
            Self::PairSubmit | Self::BotWebhook(_, _) => (Method::Post, Access::Public),
            Self::Share(_) => (Method::Get, Access::Public),
            Self::State | Self::Transcript | Self::Events | Self::Devices => {
                (Method::Get, Access::PairedDevice)
            }
            Self::Reply
            | Self::Approval
            | Self::OpenSession
            | Self::RevokeDevice
            | Self::Logout => (Method::Post, Access::PairedDevice),
            Self::Device(_) => (Method::Delete, Access::PairedDevice),
        }
    }
}

/// Split `target` into its decoded path and raw query, rejecting anything that could escape the
/// route table (fragments, bad escapes, NUL/backslash/control characters, `..`).
fn split_target(target: &str) -> Result<(Cow<'_, str>, &str), HttpError> {
    if target.contains('#') {
        return Err(HttpError::bad_request("invalid target"));
    }
    let (raw_path, query) = target.split_once('?').unwrap_or((target, ""));
    let path =
        percent_decode(raw_path, false).ok_or(HttpError::bad_request("invalid path encoding"))?;
    if !path.starts_with('/')
        || path.contains('\\')
        || path.contains("..")
        || path.chars().any(char::is_control)
    {
        return Err(HttpError::bad_request("invalid path"));
    }
    Ok((path, query))
}

pub(crate) fn route(inner: &Inner, req: &Request) -> Response {
    dispatch(inner, req).unwrap_or_else(Response::from)
}

fn dispatch(inner: &Inner, req: &Request) -> Result<Response, HttpError> {
    let (path, _query) = split_target(&req.target)?;
    let route = Route::resolve(&path).ok_or(HttpError::new(404, "not found"))?;
    if matches!(req.method, Method::Post | Method::Delete)
        && !matches!(route, Route::BotWebhook(_, _))
        && !same_origin_ok(&req.headers)
    {
        return Err(HttpError::new(403, "cross-origin request denied"));
    }
    let (allowed, access) = route.policy();
    if req.method != allowed {
        return Ok(Response::method_not_allowed(allowed.as_str()));
    }
    if let Route::Device(id) = route
        && (id.is_empty() || id.contains('/'))
    {
        return Err(HttpError::new(404, "not found"));
    }
    let device = match access {
        Access::Public => None,
        Access::PairedDevice => match authenticate(inner, &req.headers) {
            Some(device) => Some(device),
            None => {
                // A Basic challenge makes a browser stop a script's `fetch` behind a native
                // login prompt (it never settles), so the PWA would never reach /pair. Offer it
                // only to page loads and non-browser clients (no `Sec-Fetch-Mode`).
                let scripted = req
                    .headers
                    .first(super::http::Header::SecFetchMode)
                    .is_some_and(|mode| !mode.eq_ignore_ascii_case("navigate"));
                return Ok(if inner.basic_auth_allowed() && !scripted {
                    Response::unauthorized_basic()
                } else {
                    Response::unauthorized()
                });
            }
        },
    };
    match route {
        Route::App => Ok(assets::APP.serve(req)),
        Route::Manifest => Ok(assets::MANIFEST.serve(req)),
        Route::ServiceWorker => Ok(assets::SERVICE_WORKER
            .serve(req)
            .with_header("Service-Worker-Allowed", "/")),
        Route::Icon => Ok(assets::ICON.serve(req)),
        Route::Icon192 => Ok(assets::ICON_192.serve(req)),
        Route::Icon512 => Ok(assets::ICON_512.serve(req)),
        Route::TlsInfo => api::tls_info(inner),
        Route::CaCert => api::ca_cert(inner),
        Route::Pair => Ok(handle_pair_page()),
        Route::PairSubmit => handle_pair(inner, req),
        Route::State => api::state(inner, req),
        Route::Transcript => api::transcript(inner, req),
        Route::Events => api::events(inner, req),
        Route::Devices => api::devices(inner),
        Route::Reply => api::reply(inner, req),
        Route::Approval => api::approval(inner, req),
        Route::OpenSession => api::open_session(inner, req),
        Route::RevokeDevice => {
            api::revoke_from_body(inner, req, device.as_deref().unwrap_or_default())
        }
        Route::Logout => api::logout(inner, req, device.as_deref().unwrap_or_default()),
        Route::Device(id) => api::revoke(inner, id, device.as_deref().unwrap_or_default()),
        Route::Share(path) => super::share::handle(inner, path, req),
        Route::BotWebhook(bot, hook) => super::webhook::handle(inner, bot, hook, req),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_resolve_to_routes() {
        assert_eq!(Route::resolve("/"), Some(Route::App));
        assert_eq!(Route::resolve("/api/state"), Some(Route::State));
        assert_eq!(
            Route::resolve("/api/devices/revoke"),
            Some(Route::RevokeDevice)
        );
        assert_eq!(
            Route::resolve("/api/devices/abc"),
            Some(Route::Device("abc"))
        );
        assert_eq!(Route::resolve("/api/devices/"), Some(Route::Device("")));
        assert_eq!(Route::resolve("/api/state/"), None);
        assert_eq!(
            Route::resolve("/api/bots/webhooks/bot_1/hook_1"),
            Some(Route::BotWebhook("bot_1", "hook_1"))
        );
        assert_eq!(Route::resolve("/api/bots/webhooks/bot_1"), None);
        assert_eq!(Route::resolve("/api/bots/webhooks/bot_1/a/b"), None);
        assert_eq!(Route::resolve("/nope"), None);
        assert_eq!(Route::resolve(""), None);
    }

    #[test]
    fn every_api_route_requires_a_paired_device_and_pages_are_public() {
        let public = [
            Route::App,
            Route::Manifest,
            Route::ServiceWorker,
            Route::Icon,
            Route::Icon192,
            Route::Icon512,
            Route::TlsInfo,
            Route::CaCert,
            Route::Pair,
            Route::PairSubmit,
            Route::BotWebhook("bot", "hook"),
        ];
        for route in public {
            let expected = if matches!(route, Route::PairSubmit | Route::BotWebhook(_, _)) {
                Method::Post
            } else {
                Method::Get
            };
            assert_eq!(route.policy(), (expected, Access::Public), "{route:?}");
        }
        let private = [
            Route::State,
            Route::Transcript,
            Route::Events,
            Route::Devices,
            Route::Reply,
            Route::Approval,
            Route::OpenSession,
            Route::RevokeDevice,
            Route::Logout,
            Route::Device("x"),
        ];
        for route in private {
            assert_eq!(route.policy().1, Access::PairedDevice, "{route:?}");
        }
        assert_eq!(Route::State.policy().0, Method::Get);
        assert_eq!(Route::Device("x").policy().0, Method::Delete);
        assert_eq!(Route::Logout.policy().0, Method::Post);
    }

    #[test]
    fn targets_are_validated_before_routing() {
        for bad in [
            "/a#frag",
            "/%zz",
            "relative",
            "/a/../b",
            "/%2e%2e/companion.json",
            "/%2E%2E%2fx",
            "/a%5Cb",
            "/a%00b",
            "/a%0ab",
            "/..",
        ] {
            assert_eq!(
                split_target(bad).err().map(|e| e.status),
                Some(400),
                "{bad} must be rejected"
            );
        }
    }

    #[test]
    fn valid_targets_split_path_and_query() -> Result<(), HttpError> {
        let (path, query) = split_target("/pair?code=1&name=a%20b")?;
        assert_eq!(path, "/pair");
        assert_eq!(query, "code=1&name=a%20b");
        let (path, query) = split_target("/api/devices/ab%63")?;
        assert_eq!(path, "/api/devices/abc");
        assert_eq!(query, "");
        // `..` only counts in the path, never in the query.
        assert!(split_target("/pair?x=..").is_ok());
        Ok(())
    }

    #[test]
    fn scripted_requests_never_get_a_basic_challenge() -> Result<(), String> {
        // A browser holds a script's `fetch` behind a native Basic login prompt, so the PWA would
        // never see the 401 and never reach /pair (found driving the page in headless Chromium).
        let dir = crate::test_dir::TestDir::new("basic-challenge")?;
        let inner = Inner::new(
            super::super::CompanionConfig {
                bind: "127.0.0.1:7341".into(),
                data_dir: dir.to_path_buf(),
                workspace: dir.to_path_buf(),
                insecure_http: false,
                tls_proxy: false,
            },
            "123456".into(),
        )?;
        let get = |mode: Option<&str>| {
            let mut headers = super::super::http::Headers::default();
            if let Some(mode) = mode {
                headers = headers.with(super::super::http::Header::SecFetchMode, mode);
            }
            route(
                &inner,
                &Request {
                    method: Method::Get,
                    target: "/api/state".into(),
                    headers,
                    body: Vec::new(),
                },
            )
        };
        let basic = |response: &Response| {
            response
                .headers
                .iter()
                .any(|(name, value)| *name == "WWW-Authenticate" && value.starts_with("Basic"))
        };
        for mode in [Some("cors"), Some("same-origin")] {
            let response = get(mode);
            assert_eq!(response.status, 401);
            assert!(!basic(&response), "{mode:?}");
        }
        assert!(basic(&get(None)), "curl keeps the Basic challenge");
        assert!(basic(&get(Some("navigate"))), "page loads keep it too");
        Ok(())
    }
}
