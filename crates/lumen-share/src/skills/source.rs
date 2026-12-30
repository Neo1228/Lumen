use super::*;

/// A skill folder ready to preview or publish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFolder {
    pub name: String,
    pub description: String,
    pub files: Vec<BundleFile>,
}

/// Preview of a skill publish operation (shown before uploading).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishPreview {
    pub name: String,
    pub skill_count: usize,
    pub file_count: usize,
    pub total_bytes: usize,
    pub script_paths: Vec<String>,
    pub executable_paths: Vec<String>,
    pub secret_warnings: Vec<String>,
    pub digest: String,
}

/// A skill found in an import payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSkill {
    pub name: String,
    pub files: Vec<PreviewFile>,
}

/// One file in an import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
    pub script: bool,
}

/// Freshness metadata captured at fetch time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Freshness {
    pub fetched_at: u64,
    #[serde(default)]
    pub etag: String,
    #[serde(default)]
    pub last_modified: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub bundle_created_at: u64,
}

impl Freshness {}

/// Source of an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportSource {
    Bundle(Vec<u8>),
    Url(String),
    Git {
        url: String,
        revision: Option<String>,
    },
    Folder(PathBuf),
}

impl ImportSource {
    /// Classify user input: a local path, a git URL, a web URL, or raw bytes.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let trimmed = text.trim();
        if trimmed.starts_with("git@") || trimmed.starts_with("git+") || trimmed.ends_with(".git") {
            let url = trimmed.strip_prefix("git+").unwrap_or(trimmed).to_owned();
            return Self::Git {
                url,
                revision: None,
            };
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Self::Url(trimmed.to_owned());
        }
        Self::Folder(PathBuf::from(trimmed))
    }

    /// Source kind label stored in provenance.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bundle(_) => "bundle",
            Self::Url(_) => "url",
            Self::Git { .. } => "git",
            Self::Folder(_) => "path",
        }
    }

    /// Human-readable origin.
    #[must_use]
    pub fn origin(&self) -> String {
        match self {
            Self::Bundle(_) => "bundle".to_owned(),
            Self::Url(url) | Self::Git { url, .. } => url.clone(),
            Self::Folder(path) => path.display().to_string(),
        }
    }
}
