//! Slack app manifest creation: build the manifest for a bot and exchange a configuration token for
//! a new app (app id, install URL and, when requested, an app-level token for Socket Mode).

use std::time::Duration;

use serde_json::{Value, json};

use crate::connector::net::Http;
use crate::connector::{ConnectorError, validate_endpoint};
use crate::model::NAME_MAX;

/// Slack's display-name and description limits.
const DISPLAY_NAME_MAX: usize = 35;
const DESCRIPTION_MAX: usize = 140;
/// Request timeout for app creation.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Bot scopes the bot connector needs: read mentions and messages, reply, react, read users.
pub const BOT_SCOPES: &[&str] = &[
    "app_mentions:read",
    "channels:history",
    "channels:read",
    "chat:write",
    "groups:history",
    "groups:read",
    "im:history",
    "im:read",
    "im:write",
    "mpim:history",
    "mpim:read",
    "reactions:add",
    "reactions:read",
    "users:read",
];

/// Events delivered over Socket Mode.
pub const BOT_EVENTS: &[&str] = &[
    "app_mention",
    "message.channels",
    "message.groups",
    "message.im",
    "message.mpim",
    "reaction_added",
];

/// The app manifest for a bot named `name` with one-line `description`.
#[must_use]
pub fn manifest_for(name: &str, description: &str) -> Value {
    let clean_name = clip(name.trim(), DISPLAY_NAME_MAX);
    let clean_name = if clean_name.is_empty() {
        "Lumen bot".to_owned()
    } else {
        clean_name
    };
    let description = clip(description.trim(), DESCRIPTION_MAX);
    let description = if description.is_empty() {
        format!("{clean_name} - an AI teammate")
    } else {
        description
    };
    json!({
        "display_information": {
            "name": clean_name,
            "description": description,
        },
        "features": {
            "bot_user": {
                "display_name": clip(&clean_name, DISPLAY_NAME_MAX),
                "always_online": true,
            }
        },
        "oauth_config": {
            "scopes": {"bot": BOT_SCOPES}
        },
        "settings": {
            "event_subscriptions": {"bot_events": BOT_EVENTS},
            "interactivity": {"is_enabled": false},
            "org_deploy_enabled": false,
            "socket_mode_enabled": true,
            "token_rotation_enabled": false
        }
    })
}

fn clip(text: &str, max: usize) -> String {
    text.chars()
        .filter(|ch| !ch.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A Slack app created from a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionedSlackApp {
    /// Slack app id (`A…`).
    pub app_id: String,
    /// URL the owner opens to install the app into the workspace.
    pub authorize_url: String,
    /// App-level token (`xapp-…`) when Slack returned one for Socket Mode.
    pub app_token: Option<String>,
}

/// Call `apps.manifest.create` with a configuration token (`config_token`) and `generate_app_token`.
///
/// # Errors
/// The base is not an allowed endpoint, the request failed, or Slack refused the manifest.
pub fn create_app(
    base: &str,
    config_token: &str,
    manifest: &Value,
    generate_app_token: bool,
) -> Result<ProvisionedSlackApp, String> {
    let base = base.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "https://slack.com"
    } else {
        base
    };
    validate_endpoint(base)?;
    if config_token.trim().is_empty() {
        return Err("a Slack configuration token is required".to_owned());
    }
    let token = config_token.trim();
    let url = format!("{base}/api/apps.manifest.create");
    let body = json!({
        "manifest": manifest.to_string(),
        "generate_app_token": generate_app_token,
    });
    let http = Http::new(TIMEOUT);
    let reply = http
        .post_json(
            &url,
            &[("Authorization", format!("Bearer {token}"))],
            &body,
            &[token],
        )
        .map_err(describe_connector_error)?;
    if reply.status == 429 {
        return Err("Slack rate limit reached; try again shortly".to_owned());
    }
    let ok = reply
        .json
        .get("ok")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !ok {
        let error = reply
            .json
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("request_failed");
        return Err(format!("Slack refused the app manifest: {error}"));
    }
    let app_id = reply
        .json
        .get("app_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if app_id.is_empty() {
        return Err("Slack returned no app id".to_owned());
    }
    let authorize_url = reply
        .json
        .get("oauth_authorize_url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let app_token = reply
        .json
        .get("app_token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    Ok(ProvisionedSlackApp {
        app_id,
        authorize_url,
        app_token,
    })
}

fn describe_connector_error(err: ConnectorError) -> String {
    err.message
}

/// The bot name max is shared with the model; expose a manifest-safe name helper.
#[must_use]
pub fn suggested_display_name(name: &str) -> String {
    clip(name, NAME_MAX.min(DISPLAY_NAME_MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, HttpResponse};

    #[test]
    fn manifest_uses_socket_mode_bot_scopes_and_events() {
        let manifest = manifest_for("Release Helper", "Watches releases and writes notes");
        assert_eq!(manifest["display_information"]["name"], "Release Helper");
        assert_eq!(manifest["settings"]["socket_mode_enabled"], true);
        let scopes = manifest["oauth_config"]["scopes"]["bot"]
            .as_array()
            .expect("scopes");
        assert!(scopes.iter().any(|scope| scope == "chat:write"));
        assert!(scopes.iter().any(|scope| scope == "app_mentions:read"));
        let events = manifest["settings"]["event_subscriptions"]["bot_events"]
            .as_array()
            .expect("events");
        assert!(events.iter().any(|event| event == "app_mention"));
        assert!(events.iter().any(|event| event == "message.im"));
    }

    #[test]
    fn manifest_clips_long_names_and_descriptions() {
        let manifest = manifest_for(&"n".repeat(80), &"d".repeat(300));
        let name = manifest["display_information"]["name"]
            .as_str()
            .expect("name");
        assert_eq!(name.chars().count(), 35);
        let description = manifest["display_information"]["description"]
            .as_str()
            .expect("description");
        assert_eq!(description.chars().count(), 140);
        assert_eq!(suggested_display_name("  Ada  "), "Ada");
    }

    #[test]
    fn create_app_posts_the_manifest_string_with_the_config_token() {
        let fake = FakeHttp::start(|request| {
            assert_eq!(request.method, "POST");
            assert_eq!(request.path, "/api/apps.manifest.create");
            assert_eq!(request.header("authorization"), Some("Bearer xoxe-config"));
            let body = request.json();
            let manifest: Value =
                serde_json::from_str(body["manifest"].as_str().unwrap_or_default())
                    .unwrap_or(Value::Null);
            assert_eq!(manifest["settings"]["socket_mode_enabled"], true);
            assert_eq!(body["generate_app_token"], true);
            HttpResponse::json(&json!({
                "ok": true,
                "app_id": "A012ABCD0A0",
                "oauth_authorize_url": "https://slack.com/oauth/v2/authorize?client_id=1",
                "app_token": "xapp-1-token"
            }))
        });
        let app = create_app(
            &fake.url(),
            "xoxe-config",
            &manifest_for("Ada", "Helper"),
            true,
        )
        .expect("created");
        assert_eq!(app.app_id, "A012ABCD0A0");
        assert_eq!(app.app_token.as_deref(), Some("xapp-1-token"));
        assert!(app.authorize_url.contains("oauth/v2/authorize"));
        assert_eq!(fake.requests().len(), 1);
    }

    #[test]
    fn create_app_reports_slack_errors_and_rejects_plain_http() {
        let fake = FakeHttp::start(|_| {
            HttpResponse::json(&json!({"ok": false, "error": "invalid_manifest"}))
        });
        let err = create_app(&fake.url(), "xoxe-config", &manifest_for("Ada", ""), false)
            .expect_err("refused");
        assert!(err.contains("invalid_manifest"), "{err}");
        assert!(create_app("http://slack.com", "x", &Value::Null, false).is_err());
        let fake = FakeHttp::start(|_| HttpResponse::json(&json!({"ok": true, "app_id": "A1"})));
        let app = create_app(&fake.url(), "x", &manifest_for("Ada", ""), false).expect("ok");
        assert_eq!(app.app_token, None);
    }
}
