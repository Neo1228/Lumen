//! One entry point for the Integrations pane: validate an account's settings and test its token.

use crate::accounts::{Account, AuthKind, Credential, Provider};
use crate::forge::{
    AuthStatus, AzureDevOpsClient, BitbucketClient, GiteaClient, HostedReview, JiraAuth,
    JiraClient, LinearClient, github_status, gitlab_status,
};

/// What is wrong with the settings, or `None` when they are complete. Does not touch the network.
#[must_use]
pub fn validation_problem(account: &Account, secret: &str) -> Option<String> {
    let Some(provider) = account.provider() else {
        return Some("unknown provider".to_owned());
    };
    if secret.trim().is_empty() {
        return Some(format!("{} needs a token", provider.label()));
    }
    let needs_url = matches!(provider, Provider::Gitea | Provider::Jira);
    if needs_url && account.base_url.trim().is_empty() {
        return Some(format!("{} needs a site URL", provider.label()));
    }
    if !account.base_url.trim().is_empty()
        && let Some(problem) =
            lumen_common::url_policy::transport_problem(&account.base_url, provider.label())
        && !lumen_common::url_policy::insecure_allowed()
    {
        return Some(problem);
    }
    match provider {
        Provider::Jira
            if account.user.trim().is_empty()
                && account.auth != AuthKind::OAuth
                && account.base_url.contains("atlassian.net") =>
        {
            Some("Jira Cloud needs the account email (Server/Data Center: leave the email empty and use a personal access token)".to_owned())
        }
        Provider::AzureDevOps if account.workspace.trim().is_empty() && account.base_url.trim().is_empty() => {
            Some("Azure DevOps needs the organization".to_owned())
        }
        _ => None,
    }
}

/// Test `secret` against the provider the `account` names.
///
/// # Errors
/// The host was unreachable or answered with something other than a plain rejection.
pub fn test_connection(account: &Account, secret: &str) -> Result<AuthStatus, String> {
    let Some(provider) = account.provider() else {
        return Err("unknown provider".to_owned());
    };
    let cred = Credential {
        account: account.clone(),
        secret: secret.to_owned(),
    };
    let base = account.base_url.trim();
    match provider {
        Provider::GitHub => github_status(base, secret),
        Provider::GitLab => gitlab_status(base, secret),
        Provider::Bitbucket => {
            BitbucketClient::new(base, &account.workspace, "", Some(&cred)).auth_status()
        }
        Provider::Gitea => GiteaClient::new(base, "", "", Some(&cred)).auth_status(),
        Provider::AzureDevOps => {
            let root = if base.is_empty() {
                format!("https://dev.azure.com/{}", account.workspace.trim())
            } else {
                base.to_owned()
            };
            AzureDevOpsClient::new(&root, &account.project, "", Some(&cred)).auth_status()
        }
        Provider::Linear => {
            let client = if base.is_empty() {
                LinearClient::new(secret, account.auth == AuthKind::OAuth)
            } else {
                LinearClient::with_endpoint(
                    &format!("{}/graphql", base.trim_end_matches('/')),
                    secret,
                    account.auth == AuthKind::OAuth,
                )
            };
            match client.verify() {
                Ok(who) => Ok(AuthStatus {
                    connected: true,
                    user: format!("{} ({})", who.user, who.workspace_name),
                    scopes: Vec::new(),
                    rate_limit: who.rate_limit,
                    api_version: String::new(),
                }),
                Err(err) if err.to_string().contains("rejected the token") => {
                    Ok(AuthStatus::default())
                }
                Err(err) => Err(err.to_string()),
            }
        }
        Provider::Jira => {
            let auth = if account.user.trim().is_empty() {
                JiraAuth::Bearer(secret.to_owned())
            } else {
                JiraAuth::Basic {
                    email: account.user.trim().to_owned(),
                    token: secret.to_owned(),
                }
            };
            let mut client = JiraClient::new(base, &auth);
            match client.verify() {
                Ok(who) => Ok(AuthStatus {
                    connected: true,
                    user: who.display_name,
                    scopes: Vec::new(),
                    rate_limit: who.rate_limit,
                    api_version: format!("REST v{}", who.api_version),
                }),
                Err(err) if err.to_string().contains("rejected the credentials") => {
                    Ok(AuthStatus::default())
                }
                Err(err) => Err(err.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Fake, Resp, Route};

    fn account(provider: Provider, base: &str) -> Account {
        Account {
            id: "t".into(),
            provider: provider.id().into(),
            base_url: base.into(),
            ..Account::default()
        }
    }

    #[test]
    fn validation_names_the_missing_piece() {
        assert!(
            validation_problem(&account(Provider::Gitea, ""), "t")
                .unwrap()
                .contains("site URL")
        );
        assert!(
            validation_problem(&account(Provider::GitHub, ""), " ")
                .unwrap()
                .contains("needs a token")
        );
        assert!(
            validation_problem(&account(Provider::Gitea, "http://git.corp.test"), "t")
                .unwrap()
                .contains("plain http://")
        );
        assert!(
            validation_problem(&account(Provider::Gitea, "https://git.corp.test"), "t").is_none()
        );
        assert!(
            validation_problem(&account(Provider::AzureDevOps, ""), "t")
                .unwrap()
                .contains("organization")
        );
        let mut cloud = account(Provider::Jira, "https://acme.atlassian.net");
        assert!(validation_problem(&cloud, "t").unwrap().contains("email"));
        cloud.user = "me@acme.test".into();
        assert!(validation_problem(&cloud, "t").is_none());
        let server = account(Provider::Jira, "https://jira.corp.test");
        assert!(
            validation_problem(&server, "t").is_none(),
            "Server/DC uses a bare PAT"
        );
    }

    #[test]
    fn each_provider_is_tested_against_its_own_endpoint() {
        let gitea = Fake::start(vec![Route::new(
            "GET",
            "/api/v1/user",
            vec![Resp::json(200, r#"{"login":"ada"}"#)],
        )]);
        assert_eq!(
            test_connection(&account(Provider::Gitea, &gitea.base), "t")
                .unwrap()
                .user,
            "ada"
        );

        let linear = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(
                200,
                r#"{"data":{"viewer":{"name":"Ada","email":"a@x","organization":{"id":"o","urlKey":"acme","name":"Acme"}}}}"#,
            )],
        )]);
        let status = test_connection(&account(Provider::Linear, &linear.base), "k").unwrap();
        assert_eq!(status.user, "Ada (Acme)");

        let azure = Fake::start(vec![Route::new(
            "GET",
            "connectionData",
            vec![Resp::json(
                200,
                r#"{"authenticatedUser":{"providerDisplayName":"Ada"}}"#,
            )],
        )]);
        let mut az = account(Provider::AzureDevOps, &format!("{}/acme", azure.base));
        az.project = "proj".into();
        let status = test_connection(&az, "pat").unwrap();
        assert!(status.connected && status.api_version.starts_with("7.1"));

        let jira = Fake::start(vec![Route::new(
            "GET",
            "/rest/api/3/myself",
            vec![Resp::json(200, r#"{"displayName":"Ada"}"#)],
        )]);
        let mut j = account(Provider::Jira, &jira.base);
        j.user = "a@x".into();
        let status = test_connection(&j, "tok").unwrap();
        assert_eq!(
            (status.user.as_str(), status.api_version.as_str()),
            ("Ada", "REST v3")
        );

        let bb = Fake::start(vec![Route::new(
            "GET",
            "/user",
            vec![Resp::json(200, r#"{"display_name":"Ada"}"#)],
        )]);
        assert!(
            test_connection(&account(Provider::Bitbucket, &bb.base), "tok")
                .unwrap()
                .connected
        );
    }

    #[test]
    fn a_rejected_token_is_disconnected_everywhere() {
        let linear = Fake::start(vec![Route::new(
            "POST",
            "/graphql",
            vec![Resp::json(401, r#"{"errors":[{"message":"no"}]}"#)],
        )]);
        assert!(
            !test_connection(&account(Provider::Linear, &linear.base), "bad")
                .unwrap()
                .connected
        );
        let mut j = account(Provider::Jira, "");
        let jira = Fake::start(vec![Route::new(
            "GET",
            "/myself",
            vec![Resp::json(401, "{}")],
        )]);
        j.base_url = jira.base.clone();
        j.user = "a@x".into();
        assert!(!test_connection(&j, "bad").unwrap().connected);
    }
}
