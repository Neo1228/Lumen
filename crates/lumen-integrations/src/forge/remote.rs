//! Remote URL parsing and forge detection.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::process::run_bounded;

/// Forge host family a repository remote points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForgeKind {
    GitHub,
    GitLab,
    Bitbucket,
    Gitea,
    AzureDevOps,
    Unknown,
}

impl ForgeKind {
    /// Human name used in status lines and errors.
    pub fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Bitbucket => "Bitbucket",
            Self::Gitea => "Gitea",
            Self::AzureDevOps => "Azure DevOps",
            Self::Unknown => "Git",
        }
    }

    /// CLI this forge is driven through, when one exists.
    pub fn cli(self) -> Option<&'static str> {
        match self {
            Self::GitHub => Some("gh"),
            Self::GitLab => Some("glab"),
            _ => None,
        }
    }
}

/// A parsed repository remote: host family, host, owner/project and repository name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRemote {
    pub kind: ForgeKind,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub url: String,
}

impl ForgeRemote {
    /// `owner/repo`, or just the host's path when no owner was split out.
    pub fn project_path(&self) -> String {
        if self.owner.is_empty() {
            self.repo.clone()
        } else {
            format!("{}/{}", self.owner, self.repo)
        }
    }
}

/// Classify a host name (lower-case, without port) into a forge family.
fn kind_for_host(host: &str) -> ForgeKind {
    let host = host.to_ascii_lowercase();
    if host.contains("github") {
        ForgeKind::GitHub
    } else if host.contains("gitlab") {
        ForgeKind::GitLab
    } else if host.contains("bitbucket") {
        ForgeKind::Bitbucket
    } else if host.contains("dev.azure.com") || host.contains("visualstudio.com") {
        ForgeKind::AzureDevOps
    } else if host.contains("gitea") || host.contains("codeberg") || host.contains("forgejo") {
        ForgeKind::Gitea
    } else {
        ForgeKind::Unknown
    }
}

/// Strip a trailing `.git` and surrounding slashes from a repository path.
fn clean_repo(repo: &str) -> String {
    let repo = repo.trim().trim_matches('/');
    repo.strip_suffix(".git").unwrap_or(repo).to_owned()
}

/// Split an `owner/repo` path. Azure DevOps SSH paths (`v3/org/project/repo`) keep `org` as owner
/// and the project as part of the repo name.
fn split_owner_repo(host_kind: ForgeKind, path: &str) -> (String, String) {
    let path = path.trim().trim_matches('/');
    if host_kind == ForgeKind::AzureDevOps {
        if let Some(rest) = path.strip_prefix("v3/") {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 3 {
                return (
                    parts[0].to_owned(),
                    format!("{}/{}", parts[1], clean_repo(parts[2])),
                );
            }
        }
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 {
            return (
                parts[0].to_owned(),
                format!("{}/{}", parts[1], clean_repo(parts[3])),
            );
        }
    }
    match path.split_once('/') {
        Some((owner, rest)) => {
            let repo = rest.rsplit('/').next().unwrap_or(rest);
            (owner.trim_start_matches('/').to_owned(), clean_repo(repo))
        }
        None => (String::new(), clean_repo(path)),
    }
}

/// Parse an https, ssh or scp-style git remote URL. Returns `None` for local paths and junk.
pub fn parse_remote(url: &str) -> Option<ForgeRemote> {
    let raw = url.trim();
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('.') || raw.starts_with('~') {
        return None;
    }
    if raw.contains("://")
        && !(raw.starts_with("https://")
            || raw.starts_with("http://")
            || raw.starts_with("ssh://")
            || raw.starts_with("git+ssh://"))
    {
        return None;
    }
    // scp syntax: git@host:path (no scheme, a colon before any slash).
    let (host, path) = if let Some(rest) = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
    {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host);
        (host.to_owned(), path.to_owned())
    } else if let Some(rest) = raw
        .strip_prefix("ssh://")
        .or_else(|| raw.strip_prefix("git+ssh://"))
    {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = host.split(':').next().unwrap_or(host);
        (host.to_owned(), path.to_owned())
    } else {
        let (authority, path) = raw.split_once(':')?;
        if authority.contains('/') {
            return None;
        }
        let host = authority.rsplit('@').next().unwrap_or(authority);
        (host.to_owned(), path.to_owned())
    };
    if host.is_empty() || path.trim_matches('/').is_empty() {
        return None;
    }
    let kind = kind_for_host(&host);
    let (owner, repo) = split_owner_repo(kind, &path);
    if repo.is_empty() {
        return None;
    }
    Some(ForgeRemote {
        kind,
        host: host.to_ascii_lowercase(),
        owner,
        repo,
        url: raw.to_owned(),
    })
}

/// Read `remote.origin.url` from the repository at `cwd` and classify it.
pub fn detect_remote(cwd: &Path) -> Option<ForgeRemote> {
    if !cwd.is_dir() {
        return None;
    }
    let out = run_bounded(
        "git",
        &["remote", "get-url", "origin"],
        Some(cwd),
        Duration::from_secs(5),
        4096,
    )
    .ok()?;
    if !out.success || out.timed_out {
        return None;
    }
    parse_remote(&out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_https_ssh_and_scp_remotes() {
        let github = parse_remote("https://github.com/acme/lumen.git").expect("github https");
        assert_eq!(github.kind, ForgeKind::GitHub);
        assert_eq!(github.host, "github.com");
        assert_eq!(github.owner, "acme");
        assert_eq!(github.repo, "lumen");
        assert_eq!(github.project_path(), "acme/lumen");

        let ssh = parse_remote("git@gitlab.com:group/sub/lumen.git").expect("gitlab scp");
        assert_eq!(ssh.kind, ForgeKind::GitLab);
        assert_eq!(ssh.owner, "group");
        assert_eq!(ssh.repo, "lumen");

        let self_hosted =
            parse_remote("ssh://git@git.example.com:2222/team/app.git").expect("ssh url");
        assert_eq!(self_hosted.kind, ForgeKind::Unknown);
        assert_eq!(self_hosted.host, "git.example.com");
        assert_eq!(self_hosted.owner, "team");
        assert_eq!(self_hosted.repo, "app");

        let bitbucket = parse_remote("https://bitbucket.org/team/repo").expect("bitbucket");
        assert_eq!(bitbucket.kind, ForgeKind::Bitbucket);

        let gitea = parse_remote("https://codeberg.org/team/repo.git").expect("codeberg");
        assert_eq!(gitea.kind, ForgeKind::Gitea);
    }

    #[test]
    fn parses_azure_devops_ssh_and_ignores_local_paths() {
        let azure =
            parse_remote("git@ssh.dev.azure.com:v3/org/project/repo").expect("azure devops ssh");
        assert_eq!(azure.kind, ForgeKind::AzureDevOps);
        assert_eq!(azure.owner, "org");
        assert_eq!(azure.repo, "project/repo");

        assert!(parse_remote("/tmp/repo.git").is_none());
        assert!(parse_remote("file:///tmp/repo.git").is_none());
        assert!(parse_remote("./relative").is_none());
        assert!(parse_remote("not a url").is_none());
        assert!(parse_remote("https://github.com/").is_none());
    }
}
