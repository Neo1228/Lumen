//! Which origins an agent may browse.

use super::*;

pub(super) const POLICY_DIR: &str = "browser-agent";

pub(super) const MAX_POLICY_BYTES: u64 = 64 * 1024;

/// Per-workspace browser permissions: origins an agent may drive beyond localhost.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserPolicy {
    /// Normalised origins (`https://app.test`) explicitly allowed for this workspace.
    pub allowed_origins: Vec<String>,
}

/// Workspace policy file under `data_dir/browser-agent/<hash>.json`.
pub fn policy_path(data_dir: &Path, workspace: &Path) -> PathBuf {
    let canonical =
        lumen_common::paths::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let key = canonical.to_string_lossy().replace('\\', "/");
    let hash = format!("{:016x}", lumen_core::textutil::fnv1a64(key.as_bytes()));
    data_dir.join(POLICY_DIR).join(format!("{hash}.json"))
}

impl BrowserPolicy {
    /// Load the workspace policy; a missing or invalid file is the empty (localhost-only) policy.
    #[must_use]
    pub fn load(data_dir: &Path, workspace: &Path) -> Self {
        let path = policy_path(data_dir, workspace);
        // A damaged file is preserved: allowing one origin would overwrite the whole list.
        let mut policy = lumen_core::fsutil::load_store(&path, MAX_POLICY_BYTES, |bytes| {
            serde_json::from_slice::<Self>(bytes).ok()
        })
        .or_default();
        policy.allowed_origins = policy
            .allowed_origins
            .iter()
            .filter_map(|origin| normalize_origin(origin))
            .collect();
        policy
    }

    /// Persist the policy with owner-only permissions.
    pub fn save(&self, data_dir: &Path, workspace: &Path) -> Result<(), String> {
        let path = policy_path(data_dir, workspace);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("policy dir: {err}"))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        lumen_common::fs_atomic::write_private_steps(&path, text.as_bytes()).map_err(|failed| {
            use lumen_common::fs_atomic::Step;
            match failed.step {
                Step::Create => format!("policy open: {}", failed.error),
                Step::Write | Step::Flush => format!("policy write: {}", failed.error),
                Step::Rename => format!("policy rename: {}", failed.error),
            }
        })
    }

    /// Add an origin to the allow-list (idempotent) and return whether it was new.
    pub fn allow_origin(&mut self, origin: &str) -> Result<bool, String> {
        let normalized =
            normalize_origin(origin).ok_or_else(|| format!("not an http(s) origin: {origin}"))?;
        if self.allowed_origins.contains(&normalized) {
            return Ok(false);
        }
        self.allowed_origins.push(normalized);
        Ok(true)
    }

    /// Check a guarantee-facing URL against localhost, the origin allow-list and SSRF policy.
    /// `resolver` resolves remote hosts; production passes the system resolver.
    pub fn check_url_with(&self, url: &str, resolver: HostResolver<'_>) -> Result<String, String> {
        let (_scheme, host, _) = parse_page_url(url)?;
        let bare = bare_host(&host);
        if is_local_host(&bare) {
            return Ok(url.trim().to_owned());
        }
        let origin = origin_of(url).ok_or_else(|| format!("refused {url}: missing origin"))?;
        if !self.allowed_origins.contains(&origin) {
            return Err(format!(
                "refused {url}: origin {origin} is not allowed for this workspace; add it to {} under allowed_origins",
                "browser-agent policy"
            ));
        }
        validate_url_with(url, resolver).map(|validated| validated.normalized)
    }

    /// [`BrowserPolicy::check_url_with`] using the system resolver for remote hosts.
    pub fn check_url(&self, url: &str) -> Result<String, String> {
        let (_scheme, host, _) = parse_page_url(url)?;
        if is_local_host(&bare_host(&host)) {
            return Ok(url.trim().to_owned());
        }
        let origin = origin_of(url).ok_or_else(|| format!("refused {url}: missing origin"))?;
        if !self.allowed_origins.contains(&origin) {
            return Err(format!(
                "refused {url}: origin {origin} is not allowed for this workspace; add it to the workspace browser policy allowed_origins"
            ));
        }
        validate_url(url)?;
        Ok(url.trim().to_owned())
    }

    /// Whether the current page URL may be driven by the agent (no DNS lookup).
    pub fn origin_allowed(&self, url: &str) -> bool {
        let Ok((_scheme, host, _)) = parse_page_url(url) else {
            return false;
        };
        is_local_host(&bare_host(&host))
            || origin_of(url).is_some_and(|origin| self.allowed_origins.contains(&origin))
    }
}

/// Parse an `http(s)` page URL, allowing loopback host names that the SSRF fetch policy
/// deliberately rejects. Returns `(scheme, host, port)` with a lowercase host.
pub(super) fn parse_page_url(raw: &str) -> Result<(String, String, Option<u16>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_owned());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "refused {raw}: URL contains whitespace or control characters"
        ));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(format!(
            "refused {raw}: URL must start with http:// or https://"
        ));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!(
            "refused {raw}: only http and https pages can be opened"
        ));
    }
    let rest = rest.split('#').next().unwrap_or(rest);
    let authority = match rest.find(['/', '?']) {
        Some(at) => &rest[..at],
        None => rest,
    };
    if authority.is_empty() {
        return Err(format!("refused {raw}: URL has no host"));
    }
    // Browsers end the authority at a backslash too, so the host read here would not be theirs.
    if authority.contains('\\') {
        return Err(format!("refused {raw}: URL host contains a backslash"));
    }
    if authority.contains('@') {
        return Err(format!("refused {raw}: URL must not carry credentials"));
    }
    let (host, port_text) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, tail)) = bracketed.split_once(']') else {
            return Err(format!("refused {raw}: unclosed IPv6 host bracket"));
        };
        let port_text = match tail {
            "" => None,
            tail => Some(
                tail.strip_prefix(':')
                    .ok_or_else(|| format!("refused {raw}: invalid authority after IPv6 host"))?,
            ),
        };
        (host.to_owned(), port_text)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        (host.to_owned(), Some(port))
    } else {
        (authority.to_owned(), None)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err(format!("refused {raw}: URL has no host"));
    }
    let port = match port_text {
        None => None,
        Some(text) => {
            let port: u16 = text
                .parse()
                .map_err(|_| format!("refused {raw}: invalid port"))?;
            if port == 0 {
                return Err(format!("refused {raw}: invalid port 0"));
            }
            Some(port)
        }
    };
    Ok((scheme, host, port))
}

pub(super) fn bare_host(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

pub(super) fn is_local_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host == "0.0.0.0"
}

/// Normalised `scheme://host[:port]` origin with lowercase host and default ports removed.
pub fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, host, port) = parse_page_url(trimmed).ok()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host = bare_host(&host);
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Some(match port {
        Some(port) if port != default_port => format!("{scheme}://{host_part}:{port}"),
        _ => format!("{scheme}://{host_part}"),
    })
}

/// Origin of `url` without a path, query or fragment.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, host, port) = parse_page_url(url).ok()?;
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host = bare_host(&host);
    let host_part = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    Some(match port {
        Some(port) if port != default_port => format!("{scheme}://{host_part}:{port}"),
        _ => format!("{scheme}://{host_part}"),
    })
}
