use super::*;

/// Result of fetching an import source.
#[derive(Clone, Debug)]
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub freshness: Freshness,
}

/// Network fetch abstraction so tests never touch the network.
pub trait Fetcher {
    fn fetch(&self, source: &ImportSource) -> Result<Fetched, ShareError>;
}

/// Default fetcher: bundles and folders locally, public URLs through the shared SSRF policy.
#[derive(Clone, Debug, Default)]
pub struct HttpFetcher;

impl Fetcher for HttpFetcher {
    fn fetch(&self, source: &ImportSource) -> Result<Fetched, ShareError> {
        match source {
            ImportSource::Bundle(bytes) => Ok(Fetched {
                bytes: bytes.clone(),
                freshness: Freshness::default(),
            }),
            ImportSource::Url(url) => {
                let validated = lumen_common::web_policy::validate_url(url)
                    .map_err(|err| ShareError::Import(format!("URL refused: {err}")))?;
                let agent = ureq::Agent::new_with_config(
                    lumen_common::net_proxy::apply(ureq::Agent::config_builder())
                        .tls_config(
                            ureq::tls::TlsConfig::builder()
                                .provider(ureq::tls::TlsProvider::NativeTls)
                                .build(),
                        )
                        .http_status_as_error(false)
                        .timeout_global(Some(Duration::from_secs(20)))
                        .build(),
                );
                let mut response = agent
                    .get(&validated.normalized)
                    .call()
                    .map_err(|err| ShareError::Import(format!("fetch failed: {err}")))?;
                let status = response.status().as_u16();
                if !(200..300).contains(&status) {
                    return Err(ShareError::Import(format!("HTTP {status}")));
                }
                let etag = response
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let last_modified = response
                    .headers()
                    .get("last-modified")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit(bundle::MAX_ARCHIVE_BYTES as u64 + 4096)
                    .read_to_vec()
                    .map_err(|err| ShareError::Import(format!("download failed: {err}")))?;
                Ok(Fetched {
                    bytes,
                    freshness: Freshness {
                        fetched_at: lumen_core::timeutil::now_secs(),
                        etag,
                        last_modified,
                        commit: String::new(),
                        bundle_created_at: 0,
                    },
                })
            }
            ImportSource::Folder(path) => {
                let file = path.join("bundle.lumenshare");
                let bytes = fs::read(&file)?;
                Ok(Fetched {
                    bytes,
                    freshness: Freshness::default(),
                })
            }
            ImportSource::Git { .. } => Err(ShareError::Import(
                "git sources need a git backend".to_owned(),
            )),
        }
    }
}

/// Git operations used by import and repository publishing; injectable for tests.
pub trait GitBackend {
    /// Clone `url` at an optional revision into `dest`; returns the commit hash.
    fn clone(&self, url: &str, revision: Option<&str>, dest: &Path) -> Result<String, ShareError>;
    /// Copy `files` under `skills/<skill>/` in the repository at `dest`, commit and push.
    fn commit_and_push(
        &self,
        remote: &str,
        branch: Option<&str>,
        dest: &Path,
        message: &str,
    ) -> Result<String, ShareError>;
}

/// Real git via argument arrays and bounded capture.
#[derive(Clone, Debug, Default)]
pub struct SystemGit;

impl GitBackend for SystemGit {
    fn clone(&self, url: &str, revision: Option<&str>, dest: &Path) -> Result<String, ShareError> {
        let args = clone_args(url, revision, dest);
        run_git(&args)?;
        let output = run_git(&[
            "-C".to_owned(),
            dest.display().to_string(),
            "rev-parse".to_owned(),
            "HEAD".to_owned(),
        ])?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }

    fn commit_and_push(
        &self,
        remote: &str,
        branch: Option<&str>,
        dest: &Path,
        message: &str,
    ) -> Result<String, ShareError> {
        let dest_text = dest.display().to_string();
        run_git(&[
            "-C".to_owned(),
            dest_text.clone(),
            "add".to_owned(),
            "--".to_owned(),
            ".".to_owned(),
        ])?;
        run_git(&[
            "-C".to_owned(),
            dest_text.clone(),
            "-c".to_owned(),
            "user.name=Lumen".to_owned(),
            "-c".to_owned(),
            "user.email=lumen@localhost".to_owned(),
            "commit".to_owned(),
            "-m".to_owned(),
            message.to_owned(),
        ])?;
        let mut push = vec![
            "-C".to_owned(),
            dest_text,
            "push".to_owned(),
            remote.to_owned(),
        ];
        if let Some(branch) = branch {
            push.push(format!("HEAD:{branch}"));
        }
        run_git(&push)?;
        let output = run_git(&[
            "-C".to_owned(),
            dest.display().to_string(),
            "rev-parse".to_owned(),
            "HEAD".to_owned(),
        ])?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }
}

pub(super) fn clone_args(url: &str, revision: Option<&str>, dest: &Path) -> Vec<String> {
    let mut args = vec![
        "clone".to_owned(),
        "--depth".to_owned(),
        "1".to_owned(),
        "--quiet".to_owned(),
    ];
    if let Some(revision) = revision {
        args.push("--branch".to_owned());
        args.push(revision.to_owned());
    }
    args.push(url.to_owned());
    args.push(dest.display().to_string());
    args
}

pub(super) fn run_git(args: &[String]) -> Result<Vec<u8>, ShareError> {
    let mut child = lumen_common::proc::command("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| ShareError::Import(format!("could not run git: {err}")))?;
    let captured = lumen_common::proc::capture(
        &mut child,
        lumen_common::proc::CaptureLimits {
            timeout: Duration::from_secs(60),
            max_bytes: 256 * 1024,
            grace: Duration::from_secs(1),
            timeout_grace: Duration::from_millis(200),
        },
    );
    match captured.outcome {
        lumen_common::proc::WaitOutcome::Exited(status) if status.success() => Ok(captured.stdout),
        lumen_common::proc::WaitOutcome::Exited(status) => Err(ShareError::Import(format!(
            "git failed ({status}): {}",
            String::from_utf8_lossy(&captured.stderr).trim()
        ))),
        lumen_common::proc::WaitOutcome::TimedOut => {
            Err(ShareError::Import("git timed out".to_owned()))
        }
        lumen_common::proc::WaitOutcome::Failed(err) => {
            Err(ShareError::Import(format!("git failed: {err}")))
        }
    }
}
