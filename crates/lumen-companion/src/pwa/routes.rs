//! Request routing: target validation, CSRF, method and authentication policy per route.

use std::borrow::Cow;

use super::api;
use super::assets;
use super::auth::{authenticate, handle_pair, handle_pair_page, same_origin_ok};
use super::http::url::percent_decode;
use super::http::{Header, Headers, HttpError, Method, Request, Response};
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
    ApprovalContent,
    Stop,
    OpenSession,
    Task,
    Changes,
    Diff,
    Strings,
    Terminal,
    TerminalInput,
    TerminalViewport,
    TerminalRelease,
    TerminalRestore,
    TerminalSelect,
    TerminalCreate,
    TerminalClose,
    RevokeDevice,
    Logout,
    PushKey,
    PushSubscribe,
    PushUnsubscribe,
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
            "/strings.js" => Self::Strings,
            "/api/task" => Self::Task,
            "/api/changes" => Self::Changes,
            "/api/diff" => Self::Diff,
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
            "/api/approval/content" => Self::ApprovalContent,
            "/api/stop" => Self::Stop,
            "/api/open" => Self::OpenSession,
            "/api/terminal" => Self::Terminal,
            "/api/terminal/input" => Self::TerminalInput,
            "/api/terminal/viewport" => Self::TerminalViewport,
            "/api/terminal/release" => Self::TerminalRelease,
            "/api/terminal/restore" => Self::TerminalRestore,
            "/api/terminal/select" => Self::TerminalSelect,
            "/api/terminal/create" => Self::TerminalCreate,
            "/api/terminal/close" => Self::TerminalClose,
            "/api/devices/revoke" => Self::RevokeDevice,
            "/api/logout" => Self::Logout,
            "/api/push/key" => Self::PushKey,
            "/api/push/subscribe" => Self::PushSubscribe,
            "/api/push/unsubscribe" => Self::PushUnsubscribe,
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
            | Self::Strings
            | Self::Pair => (Method::Get, Access::Public),
            Self::PairSubmit | Self::BotWebhook(_, _) => (Method::Post, Access::Public),
            Self::Share(_) => (Method::Get, Access::Public),
            Self::State
            | Self::Transcript
            | Self::Events
            | Self::Devices
            | Self::Changes
            | Self::Diff
            | Self::ApprovalContent
            | Self::Terminal
            | Self::PushKey => (Method::Get, Access::PairedDevice),
            Self::Reply
            | Self::Task
            | Self::Approval
            | Self::Stop
            | Self::OpenSession
            | Self::TerminalInput
            | Self::TerminalViewport
            | Self::TerminalRelease
            | Self::TerminalRestore
            | Self::TerminalSelect
            | Self::TerminalCreate
            | Self::TerminalClose
            | Self::RevokeDevice
            | Self::Logout
            | Self::PushSubscribe
            | Self::PushUnsubscribe => (Method::Post, Access::PairedDevice),
            Self::Device(_) => (Method::Delete, Access::PairedDevice),
        }
    }
}

/// DNS rebinding guard: a plain loopback listener with no declared proxy only answers to its own
/// names (and a tailnet name, for a `tailscale serve` set up by hand).
fn host_ok(inner: &Inner, headers: &Headers) -> bool {
    if inner.config.tls_proxy || !crate::companion::is_loopback(&inner.config.bind) {
        return true;
    }
    headers.first(Header::Host).is_none_or(|host| {
        let host = host.trim().to_ascii_lowercase();
        let name = match host.rsplit_once(':') {
            Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => &host,
        };
        crate::companion::is_loopback(name) || name.ends_with(".ts.net")
    })
}

/// What `tailscale` adds to a proxied request decides who may go on. Bot webhooks prove
/// themselves with their own signature and may come from the internet or from a tagged machine.
/// The login header never grants anything: a paired device is still required.
fn tailnet_ok(inner: &Inner, route: Route<'_>, headers: &Headers) -> Result<(), HttpError> {
    if matches!(route, Route::BotWebhook(..)) {
        return Ok(());
    }
    if headers.first(Header::TailscaleFunnelRequest).is_some() {
        return Err(HttpError::new(
            403,
            "Lumen is not available from the internet through Tailscale Funnel",
        ));
    }
    if inner.tailnet_logins.is_empty() {
        return Ok(());
    }
    // A request without any mark of a proxy was made on this computer.
    let proxied = [
        Header::ForwardedFor,
        Header::ForwardedHost,
        Header::TailscaleUserLogin,
    ]
    .into_iter()
    .any(|header| headers.first(header).is_some())
        || headers.all(Header::Host).any(|host| {
            host.split(':')
                .next()
                .is_some_and(|name| name.trim().to_ascii_lowercase().ends_with(".ts.net"))
        });
    if !proxied {
        return Ok(());
    }
    let mut logins = headers.all(Header::TailscaleUserLogin);
    match (logins.next(), logins.next()) {
        (Some(login), None) if crate::tailnet::login_allowed(login, &inner.tailnet_logins) => {
            Ok(())
        }
        _ => Err(HttpError::new(
            403,
            "This Tailscale account may not open Lumen. Sign the phone in with the same account \
             as the computer, or turn off the account check in Settings, Mobile.",
        )),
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
    if !host_ok(inner, &req.headers) {
        return Err(HttpError::new(403, "unexpected host"));
    }
    tailnet_ok(inner, route, &req.headers)?;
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
                    .first(Header::SecFetchMode)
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
        Route::Devices => api::devices(inner, device.as_deref().unwrap_or_default()),
        Route::Reply => api::reply(inner, req),
        Route::Task => api::task(inner, req),
        Route::Changes => api::changes(inner, req),
        Route::Diff => api::diff(inner, req),
        Route::Strings => Ok(assets::STRINGS.serve(req)),
        Route::Approval => api::approval(inner, req),
        Route::ApprovalContent => api::approval_content(inner, req),
        Route::Stop => api::stop(inner, req),
        Route::OpenSession => api::open_session(inner, req),
        Route::Terminal => api::terminal(inner),
        Route::TerminalInput => api::terminal_input(inner, req),
        Route::TerminalViewport => api::terminal_viewport(inner, req),
        Route::TerminalRelease => api::terminal_release(inner),
        Route::TerminalRestore => api::terminal_restore(inner),
        Route::TerminalSelect => api::terminal_select(inner, req),
        Route::TerminalCreate => api::terminal_create(inner),
        Route::TerminalClose => api::terminal_close(inner),
        Route::RevokeDevice => {
            api::revoke_from_body(inner, req, device.as_deref().unwrap_or_default())
        }
        Route::Logout => api::logout(inner, req, device.as_deref().unwrap_or_default()),
        Route::PushKey => api::push_key(inner),
        Route::PushSubscribe => {
            api::push_subscribe(inner, req, device.as_deref().unwrap_or_default())
        }
        Route::PushUnsubscribe => {
            api::push_unsubscribe(inner, device.as_deref().unwrap_or_default())
        }
        Route::Device(id) => api::revoke(inner, id, device.as_deref().unwrap_or_default()),
        Route::Share(path) => super::share::handle(inner, path, req),
        Route::BotWebhook(bot, hook) => super::webhook::handle(inner, bot, hook, req),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            Route::Strings,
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
            Route::ApprovalContent,
            Route::Stop,
            Route::OpenSession,
            Route::Task,
            Route::Changes,
            Route::Diff,
            Route::Terminal,
            Route::TerminalInput,
            Route::TerminalViewport,
            Route::TerminalRelease,
            Route::TerminalRestore,
            Route::TerminalSelect,
            Route::TerminalCreate,
            Route::TerminalClose,
            Route::RevokeDevice,
            Route::Logout,
            Route::PushKey,
            Route::PushSubscribe,
            Route::PushUnsubscribe,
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
}
