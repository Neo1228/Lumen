//! Token checks for GitHub and GitLab: who the token is, which scopes it carries and how much of the
//! rate limit is left. Self-managed hosts are addressed by base URL.

use serde_json::Value;

use super::hosted::{AuthStatus, ensure_ok, str_at};
use crate::rest::Call;

/// Production API root of GitHub.
const GITHUB_API: &str = "https://api.github.com";

/// API root for a GitHub web base: `https://github.com` maps to `api.github.com`, any other host
/// (Enterprise Server) to `<base>/api/v3`.
#[must_use]
pub fn github_api_root(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() || crate::accounts::host_of(base) == "github.com" {
        GITHUB_API.to_owned()
    } else if base.ends_with("/api/v3") || base.starts_with("https://api.") {
        base.to_owned()
    } else {
        format!("{base}/api/v3")
    }
}

/// Verify a GitHub token against `GET /user` and read its scopes and `core` rate limit.
///
/// # Errors
/// The host was unreachable or answered with a failure other than a plain rejection.
pub fn github_status(base: &str, token: &str) -> Result<AuthStatus, String> {
    let root = github_api_root(base);
    let reply = Call::new("GET", format!("{root}/user"))
        .header("Authorization", format!("Bearer {token}"))
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .map_err(|e| e.to_string())?;
    if reply.status == 401 {
        return Ok(AuthStatus::default());
    }
    let reply = ensure_ok("GitHub", reply)?;
    let body = reply.json().map_err(|e| e.to_string())?;
    // Classic tokens list scopes in a header; fine-grained tokens send none.
    let scopes = reply
        .header("x-oauth-scopes")
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(AuthStatus {
        connected: true,
        user: str_at(&body, "/login"),
        scopes,
        rate_limit: reply.rate_limit(),
        api_version: String::new(),
    })
}

/// Whether `cli --version` runs: the CLI is installed.
#[must_use]
pub fn cli_available(cli: &str) -> bool {
    super::process::run_cli(
        cli,
        &["--version"],
        None,
        super::CLI_PROBE_TIMEOUT,
        16 * 1024,
    )
    .is_ok()
}

/// Whether `cli auth status` (`gh` or `glab`) succeeds: some account is signed in.
#[must_use]
pub fn cli_authenticated(cli: &str) -> bool {
    super::process::run_cli(
        cli,
        &["auth", "status"],
        None,
        super::CLI_PROBE_TIMEOUT,
        64 * 1024,
    )
    .is_ok()
}

/// The token `program auth token` prints for `hostname` (empty: the default host).
///
/// # Errors
/// The CLI is missing, not signed in, or printed nothing.
pub fn cli_token(program: &str, hostname: &str) -> Result<String, String> {
    let mut args = vec!["auth", "token"];
    if !hostname.trim().is_empty() {
        args.extend(["--hostname", hostname.trim()]);
    }
    let out = super::process::run_cli(program, &args, None, super::CLI_PROBE_TIMEOUT, 16 * 1024)
        .map_err(|e| e.to_string())?;
    let token = out.trim().to_owned();
    if token.is_empty() || token.contains(char::is_whitespace) {
        return Err(format!(
            "{program} did not print a token; run `{program} auth login`"
        ));
    }
    Ok(token)
}

/// API root of a GitLab web base (`https://gitlab.com` when empty).
#[must_use]
pub fn gitlab_api_root(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "https://gitlab.com"
    } else {
        base
    };
    if base.ends_with("/api/v4") {
        base.to_owned()
    } else {
        format!("{base}/api/v4")
    }
}

/// Verify a GitLab token against `GET /user`, then read the token's scopes from
/// `GET /personal_access_tokens/self` (absent for OAuth tokens).
///
/// # Errors
/// The host was unreachable or answered with a failure other than a plain rejection.
pub fn gitlab_status(base: &str, token: &str) -> Result<AuthStatus, String> {
    let root = gitlab_api_root(base);
    let reply = Call::new("GET", format!("{root}/user"))
        .header("PRIVATE-TOKEN", token)
        .send()
        .map_err(|e| e.to_string())?;
    if reply.status == 401 {
        return Ok(AuthStatus::default());
    }
    let reply = ensure_ok("GitLab", reply)?;
    let body = reply.json().map_err(|e| e.to_string())?;
    let rate_limit = reply.rate_limit();
    let scopes = Call::new("GET", format!("{root}/personal_access_tokens/self"))
        .header("PRIVATE-TOKEN", token)
        .send()
        .ok()
        .filter(crate::rest::Reply::ok)
        .and_then(|r| r.json().ok())
        .and_then(|v| v.get("scopes").and_then(Value::as_array).cloned())
        .map(|list| {
            list.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    Ok(AuthStatus {
        connected: true,
        user: str_at(&body, "/username"),
        scopes,
        rate_limit,
        api_version: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Fake, Resp, Route};

    #[cfg(unix)]
    fn fake_cli(dir: &std::path::Path, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("gh");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    /// A freshly written script can hit ETXTBSY while another test thread forks; try again.
    #[cfg(unix)]
    fn retry_value<T>(mut f: impl FnMut() -> Option<T>) -> Option<T> {
        for _ in 0..5 {
            if let Some(v) = f() {
                return Some(v);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        None
    }

    #[cfg(unix)]
    fn retry(mut f: impl FnMut() -> bool) -> bool {
        retry_value(|| f().then_some(())).is_some()
    }

    #[cfg(unix)]
    #[test]
    fn a_fake_cli_supplies_the_token_and_the_signed_in_state() {
        let dir = std::env::temp_dir().join(format!("lumen-fakegh-{}", std::process::id()));
        let ok = fake_cli(
            &dir,
            r#"case "$1 $2" in "auth token") [ "$3" = "--hostname" ] && echo "ghe-$4" || echo gho_fromcli;; "auth status") exit 0;; esac"#,
        );
        assert_eq!(cli_token(&ok, "").unwrap(), "gho_fromcli");
        assert_eq!(
            cli_token(&ok, "ghe.corp.test").unwrap(),
            "ghe-ghe.corp.test"
        );
        assert!(retry(|| cli_authenticated(&ok)));
        let dir2 = std::env::temp_dir().join(format!("lumen-fakegh2-{}", std::process::id()));
        let out = fake_cli(&dir2, "echo 'You are not logged in' >&2; exit 1");
        assert!(cli_token(&out, "").is_err());
        assert!(!cli_authenticated(&out));
        assert!(cli_token("/nonexistent/gh", "").is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn api_roots_follow_the_host() {
        assert_eq!(github_api_root(""), "https://api.github.com");
        assert_eq!(
            github_api_root("https://github.com/"),
            "https://api.github.com"
        );
        assert_eq!(
            github_api_root("https://ghe.corp.test"),
            "https://ghe.corp.test/api/v3"
        );
        assert_eq!(
            github_api_root("https://ghe.corp.test/api/v3"),
            "https://ghe.corp.test/api/v3"
        );
        assert_eq!(gitlab_api_root(""), "https://gitlab.com/api/v4");
        assert_eq!(
            gitlab_api_root("https://git.corp.test/"),
            "https://git.corp.test/api/v4"
        );
    }

    /// Headers and body follow the GitHub REST documentation example for `GET /user`.
    #[test]
    fn github_status_reads_scopes_and_the_core_limit() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/api/v3/user",
            vec![
                Resp::json(200, r#"{"login":"octocat","id":1}"#)
                    .with("X-OAuth-Scopes", "repo, read:org")
                    .with("X-RateLimit-Limit", "5000")
                    .with("X-RateLimit-Remaining", "4966")
                    .with("X-RateLimit-Reset", "1691591363")
                    .with("X-RateLimit-Resource", "core"),
            ],
        )]);
        let status = github_status(&fake.base, "ghp_x").unwrap();
        assert_eq!(status.user, "octocat");
        assert_eq!(status.scopes, ["repo", "read:org"]);
        let limit = status.rate_limit.unwrap();
        assert_eq!(
            (limit.remaining, limit.resource.as_str()),
            (Some(4966), "core")
        );
        assert_eq!(fake.seen()[0].header("authorization"), Some("Bearer ghp_x"));
    }

    #[test]
    fn a_rejected_github_token_is_a_disconnected_status() {
        let fake = Fake::start(vec![Route::new(
            "GET",
            "/user",
            vec![Resp::json(401, r#"{"message":"Bad credentials"}"#)],
        )]);
        assert!(!github_status(&fake.base, "bad").unwrap().connected);
    }

    #[test]
    fn gitlab_status_reads_the_user_scopes_and_rate_limit() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/api/v4/user",
                vec![
                    Resp::json(200, r#"{"username":"ada","id":7}"#)
                        .with("RateLimit-Limit", "2000")
                        .with("RateLimit-Remaining", "1990")
                        .with("RateLimit-Reset", "1691591363"),
                ],
            ),
            Route::new(
                "GET",
                "/personal_access_tokens/self",
                vec![Resp::json(
                    200,
                    r#"{"id":1,"name":"lumen","scopes":["api","read_user"],"active":true}"#,
                )],
            ),
        ]);
        let status = gitlab_status(&fake.base, "glpat-x").unwrap();
        assert_eq!(status.user, "ada");
        assert_eq!(status.scopes, ["api", "read_user"]);
        assert_eq!(status.rate_limit.unwrap().limit, Some(2000));
        assert_eq!(fake.seen()[0].header("private-token"), Some("glpat-x"));
    }

    #[test]
    fn gitlab_oauth_tokens_without_the_pat_endpoint_still_connect() {
        let fake = Fake::start(vec![
            Route::new(
                "GET",
                "/api/v4/user",
                vec![Resp::json(200, r#"{"username":"ada"}"#)],
            ),
            Route::new(
                "GET",
                "/personal_access_tokens/self",
                vec![Resp::json(404, "{}")],
            ),
        ]);
        let status = gitlab_status(&fake.base, "oauth").unwrap();
        assert!(status.connected && status.scopes.is_empty());
    }
}
