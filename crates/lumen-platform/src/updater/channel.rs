//! Release channels and the platform a payload is built for.

use serde::{Deserialize, Serialize};

use crate::version::Version;

/// Which releases an install follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Final releases only.
    #[default]
    Stable,
    /// Final releases and pre-releases (`-beta.N`, `-rc.N`).
    Beta,
}

impl Channel {
    /// Both channels, in picker order.
    pub const ALL: [Self; 2] = [Self::Stable, Self::Beta];

    /// Lowercase name used in settings and manifests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    /// Parse a channel name (case-insensitive); `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "stable" => Some(Self::Stable),
            "beta" => Some(Self::Beta),
            _ => None,
        }
    }

    /// Whether a release of `version` is offered on this channel.
    #[must_use]
    pub fn accepts(self, version: &Version) -> bool {
        match self {
            Self::Stable => !version.is_prerelease(),
            Self::Beta => true,
        }
    }

    /// The other channel (the picker toggles between the two).
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Stable => Self::Beta,
            Self::Beta => Self::Stable,
        }
    }
}

/// Operating system family of a payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Macos,
    Linux,
    Windows,
}

/// CPU architecture of a payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arch {
    X86_64,
    Aarch64,
}

/// The platform an update is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub os: Os,
    pub arch: Arch,
}

impl Target {
    /// The platform this binary was built for.
    #[must_use]
    pub const fn current() -> Self {
        let os = if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        let arch = if cfg!(target_arch = "aarch64") {
            Arch::Aarch64
        } else {
            Arch::X86_64
        };
        Self { os, arch }
    }
}

impl Os {
    /// Parse a manifest `os` field or an asset-name token.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "macos" | "darwin" | "mac" | "osx" => Some(Self::Macos),
            "linux" => Some(Self::Linux),
            "windows" | "win" | "win32" => Some(Self::Windows),
            _ => None,
        }
    }
}

impl Arch {
    /// Parse a manifest `arch` field or an asset-name token.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "x86_64" | "x64" | "amd64" | "x86-64" => Some(Self::X86_64),
            "aarch64" | "arm64" => Some(Self::Aarch64),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_filter_prereleases() {
        let stable = Version::parse("1.0.0").expect("v");
        let beta = Version::parse("1.1.0-beta.1").expect("v");
        assert!(Channel::Stable.accepts(&stable));
        assert!(!Channel::Stable.accepts(&beta));
        assert!(Channel::Beta.accepts(&stable) && Channel::Beta.accepts(&beta));
        assert_eq!(Channel::parse(" Beta "), Some(Channel::Beta));
        assert_eq!(Channel::parse("nightly"), None);
        assert_eq!(Channel::Stable.other(), Channel::Beta);
    }

    #[test]
    fn platform_tokens_cover_common_spellings() {
        assert_eq!(Os::parse("Darwin"), Some(Os::Macos));
        assert_eq!(Os::parse("win"), Some(Os::Windows));
        assert_eq!(Arch::parse("arm64"), Some(Arch::Aarch64));
        assert_eq!(Arch::parse("amd64"), Some(Arch::X86_64));
        assert_eq!(Arch::parse("riscv"), None);
    }
}
