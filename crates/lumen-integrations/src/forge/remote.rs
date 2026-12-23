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

    /// Web page of lines `first..=last` of `path` (repository relative) at revision `rev`.
    pub fn file_url(&self, rev: &str, path: &str, first: usize, last: usize) -> Option<String> {
        if rev.is_empty() || !rev.chars().all(|c| c.is_ascii_hexdigit()) || path.is_empty() {
            return None;
        }
        let (host, project) = (&self.host, self.project_path());
        let path = encode_path(path);
        let range = last > first;
        let anchor = |sep: &str| {
            if range {
                format!("#L{first}{sep}{last}")
            } else {
                format!("#L{first}")
            }
        };
        match self.kind {
            ForgeKind::GitHub => Some(format!(
                "https://{host}/{project}/blob/{rev}/{path}{}",
                anchor("-L")
            )),
            ForgeKind::Gitea => Some(format!(
                "https://{host}/{project}/src/commit/{rev}/{path}{}",
                anchor("-L")
            )),
            ForgeKind::GitLab => Some(format!(
                "https://{host}/{project}/-/blob/{rev}/{path}{}",
                anchor("-")
            )),
            ForgeKind::Bitbucket => {
                let end = if range {
                    format!(":{last}")
                } else {
                    String::new()
                };
                Some(format!(
                    "https://{host}/{project}/src/{rev}/{path}#lines-{first}{end}"
                ))
            }
            ForgeKind::AzureDevOps => {
                let (project_name, repo) = self.repo.split_once('/')?;
                let end = last.max(first) + 1;
                Some(format!(
                    "https://{host}/{}/{project_name}/_git/{repo}?path=/{path}&version=GC{rev}&line={first}&lineEnd={end}&lineStartColumn=1&lineEndColumn=1",
                    self.owner
                ))
            }
            ForgeKind::Unknown => None,
        }
    }

    /// Web page of commit `sha` on the host, when the host family has a known layout.
    pub fn commit_url(&self, sha: &str) -> Option<String> {
        let sha = sha.trim();
        if sha.is_empty() || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let host = &self.host;
        let project = self.project_path();
        match self.kind {
            ForgeKind::GitHub | ForgeKind::Gitea => {
                Some(format!("https://{host}/{project}/commit/{sha}"))
            }
            ForgeKind::GitLab => Some(format!("https://{host}/{project}/-/commit/{sha}")),
            ForgeKind::Bitbucket => Some(format!("https://{host}/{project}/commits/{sha}")),
            ForgeKind::AzureDevOps => {
                let (project_name, repo) = self.repo.split_once('/')?;
                Some(format!(
                    "https://{host}/{}/{project_name}/_git/{repo}/commit/{sha}",
                    self.owner
                ))
            }
            ForgeKind::Unknown => None,
        }
    }
}

/// Percent-encode a repository path, keeping its slashes.
fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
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
    // The repository is the last segment; everything before it is the owner, which keeps GitLab
    // subgroups (`group/sub/repo`) whole.
    match path.rsplit_once('/') {
        Some((owner, repo)) => (owner.trim_matches('/').to_owned(), clean_repo(repo)),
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
    fn gitlab_subgroups_stay_in_the_owner() {
        let remote = parse_remote("git@gitlab.com:group/sub/team/repo.git")
            .unwrap_or_else(|| panic!("remote parses"));
        assert_eq!(remote.owner, "group/sub/team");
        assert_eq!(remote.repo, "repo");
        assert_eq!(
            remote.commit_url("abc123").as_deref(),
            Some("https://gitlab.com/group/sub/team/repo/-/commit/abc123")
        );
    }

    #[test]
    fn file_urls_follow_the_host_layout() {
        let url = |remote: &str, last| {
            parse_remote(remote).and_then(|r| r.file_url("0a1b", "src/a b.rs", 3, last))
        };
        assert_eq!(
            url("git@github.com:acme/widgets.git", 5).as_deref(),
            Some("https://github.com/acme/widgets/blob/0a1b/src/a%20b.rs#L3-L5")
        );
        assert_eq!(
            url("https://gitlab.com/group/repo", 3).as_deref(),
            Some("https://gitlab.com/group/repo/-/blob/0a1b/src/a%20b.rs#L3")
        );
    }

    #[test]
    fn commit_urls_follow_the_host_layout() {
        let github = parse_remote("https://github.com/acme/widgets.git")
            .unwrap_or_else(|| panic!("remote parses"));
        assert_eq!(
            github.commit_url("0a1b").as_deref(),
            Some("https://github.com/acme/widgets/commit/0a1b")
        );
        assert_eq!(github.commit_url("--web"), None);
    }
}
