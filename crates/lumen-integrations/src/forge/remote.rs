//! Remote URL parsing and forge detection.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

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

/// What names the forge behind a custom domain, injected so it can be tested without this
/// machine's accounts, environment, CLIs or SSH configuration.
struct HostLookup<'a> {
    /// A connected account for the host.
    account: &'a dyn Fn(&str) -> Option<ForgeKind>,
    env: &'a dyn Fn(&str) -> Option<String>,
    /// Whether `gh` / `glab` is signed in to the host.
    signed_in: &'a dyn Fn(ForgeKind, &str) -> bool,
    /// The real host behind an SSH config alias.
    ssh_hostname: &'a dyn Fn(&str) -> Option<String>,
}

/// Classify `remote` when its host name alone does not say: a self-managed GitHub or GitLab on a
/// custom domain, or an SSH config alias.
fn classify_host(mut remote: ForgeRemote, lookup: &HostLookup<'_>) -> ForgeRemote {
    let ssh = !remote.url.starts_with("http://") && !remote.url.starts_with("https://");
    // A name without a dot is an alias, whatever it looks like.
    if ssh
        && (remote.kind == ForgeKind::Unknown || !remote.host.contains('.'))
        && let Some(real) = (lookup.ssh_hostname)(&remote.host)
        && !real.eq_ignore_ascii_case(&remote.host)
    {
        remote.host = real.to_ascii_lowercase();
        remote.kind = kind_for_host(&remote.host);
    }
    if remote.kind != ForgeKind::Unknown {
        return remote;
    }
    let env_names = |key: &str| {
        (lookup.env)(key).is_some_and(|value| crate::accounts::host_of(value.trim()) == remote.host)
    };
    let kind = (lookup.account)(&remote.host)
        .or_else(|| env_names("GH_HOST").then_some(ForgeKind::GitHub))
        .or_else(|| env_names("GITLAB_HOST").then_some(ForgeKind::GitLab))
        .or_else(|| {
            [ForgeKind::GitHub, ForgeKind::GitLab]
                .into_iter()
                .find(|kind| (lookup.signed_in)(*kind, &remote.host))
        });
    if let Some(kind) = kind {
        remote.kind = kind;
    }
    remote
}

fn kind_of_provider(provider: crate::accounts::Provider) -> Option<ForgeKind> {
    use crate::accounts::Provider;
    match provider {
        Provider::GitHub => Some(ForgeKind::GitHub),
        Provider::GitLab => Some(ForgeKind::GitLab),
        Provider::Bitbucket => Some(ForgeKind::Bitbucket),
        Provider::Gitea => Some(ForgeKind::Gitea),
        Provider::AzureDevOps => Some(ForgeKind::AzureDevOps),
        Provider::Linear | Provider::Jira => None,
    }
}

/// How long one probe answer is reused.
const PROBE_TTL: Duration = Duration::from_secs(300);

/// `probe(key)`, remembered for [`PROBE_TTL`]: the CLIs check their token over the network.
fn remembered(key: String, probe: impl FnOnce() -> Option<String>) -> Option<String> {
    type Cache = Mutex<HashMap<String, (Instant, Option<String>)>>;
    static CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);
    if let Ok(known) = CACHE.lock()
        && let Some((at, answer)) = known.get(&key)
        && at.elapsed() < PROBE_TTL
    {
        return answer.clone();
    }
    let answer = probe();
    if let Ok(mut known) = CACHE.lock() {
        known.insert(key, (Instant::now(), answer.clone()));
    }
    answer
}

fn cli_signed_in(kind: ForgeKind, host: &str) -> bool {
    let Some(cli) = kind.cli() else {
        return false;
    };
    remembered(format!("{cli}:{host}"), || {
        run_bounded(
            cli,
            &["auth", "status", "--hostname", host],
            None,
            Duration::from_secs(5),
            16 * 1024,
        )
        .ok()
        .filter(|out| out.success && !out.timed_out)
        .map(|_| String::new())
    })
    .is_some()
}

fn ssh_hostname(alias: &str) -> Option<String> {
    // `ssh -G` prints the effective configuration without connecting.
    if alias.starts_with('-') {
        return None;
    }
    remembered(format!("ssh:{alias}"), || {
        let out = run_bounded(
            "ssh",
            &["-G", alias],
            None,
            Duration::from_secs(3),
            64 * 1024,
        )
        .ok()
        .filter(|out| out.success && !out.timed_out)?;
        out.stdout
            .lines()
            .find_map(|line| line.strip_prefix("hostname "))
            .map(|host| host.trim().to_owned())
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
    let remote = parse_remote(&out.stdout)?;
    Some(classify_host(
        remote,
        &HostLookup {
            account: &|host| crate::accounts::provider_for_host(host).and_then(kind_of_provider),
            env: &|key| lumen_common::proc::login_env::var(key).ok(),
            signed_in: &cli_signed_in,
            ssh_hostname: &ssh_hostname,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify(
        url: &str,
        account: Option<ForgeKind>,
        env: (&str, &str),
        cli: Option<ForgeKind>,
        alias: Option<&str>,
    ) -> ForgeRemote {
        let remote = parse_remote(url).unwrap_or_else(|| panic!("remote parses: {url}"));
        classify_host(
            remote,
            &HostLookup {
                account: &|_| account,
                env: &|key| (key == env.0).then(|| env.1.to_owned()),
                signed_in: &|kind, _| cli == Some(kind),
                ssh_hostname: &|_| alias.map(str::to_owned),
            },
        )
    }

    #[test]
    fn a_custom_domain_takes_the_family_of_its_account_env_or_cli() {
        let url = "https://git.corp.test/acme/widgets.git";
        let none = ("", "");
        assert_eq!(
            classify(url, None, none, None, None).kind,
            ForgeKind::Unknown
        );
        assert_eq!(
            classify(url, Some(ForgeKind::GitHub), none, None, None).kind,
            ForgeKind::GitHub
        );
        let env = ("GITLAB_HOST", "https://git.corp.test/");
        assert_eq!(classify(url, None, env, None, None).kind, ForgeKind::GitLab);
        let other = ("GH_HOST", "elsewhere.test");
        assert_eq!(
            classify(url, None, other, None, None).kind,
            ForgeKind::Unknown
        );
        assert_eq!(
            classify(url, None, none, Some(ForgeKind::GitLab), None).kind,
            ForgeKind::GitLab
        );
    }

    #[test]
    fn an_ssh_alias_resolves_to_the_real_host() {
        let none = ("", "");
        let remote = classify(
            "git@work:acme/widgets.git",
            None,
            none,
            None,
            Some("github.com"),
        );
        assert_eq!(
            (remote.kind, remote.host.as_str()),
            (ForgeKind::GitHub, "github.com")
        );
        // An https address is never an SSH alias.
        let web = classify(
            "https://git.corp.test/acme/widgets",
            None,
            none,
            None,
            Some("github.com"),
        );
        assert_eq!(web.host, "git.corp.test");
    }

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
