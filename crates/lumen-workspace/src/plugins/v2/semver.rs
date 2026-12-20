//! Minimal semantic-version handling for plugin versions and `engines` floors.

use std::cmp::Ordering;

/// `major.minor.patch` with an optional pre-release tag (build metadata is dropped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    /// Strict semver: three numeric parts without leading zeros, optional `-pre`, optional `+build`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (core, _build) = text.split_once('+').unwrap_or((text, ""));
        let (core, pre) = match core.split_once('-') {
            Some((core, pre)) => {
                if pre.is_empty()
                    || !pre
                        .split('.')
                        .all(|part| !part.is_empty() && part.bytes().all(is_pre_byte))
                {
                    return None;
                }
                (core, Some(pre.to_owned()))
            }
            None => (core, None),
        };
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    /// A version with the three numeric parts only.
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
            pre: None,
        }
    }
}

fn is_pre_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}

fn number(part: &str) -> Option<u64> {
    if part.is_empty() || (part.len() > 1 && part.starts_with('0')) {
        return None;
    }
    if !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_pre(a, b),
            })
    }
}

fn compare_pre(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let order = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

/// Parse an `engines` floor such as `>=0.1.0`.
pub fn parse_floor(text: &str) -> Option<Version> {
    let rest = text.trim().strip_prefix(">=")?;
    Version::parse(rest.trim())
}

/// Parse a host API version `major.minor` (`1.4`).
pub fn parse_api(text: &str) -> Option<(u32, u32)> {
    let (major, minor) = text.trim().split_once('.')?;
    let major = number(major)?.try_into().ok()?;
    let minor = number(minor)?.try_into().ok()?;
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders() {
        let a = Version::parse("1.2.3").map(|v| v.to_string());
        assert_eq!(a.as_deref(), Some("1.2.3"));
        assert!(Version::parse("1.2").is_none());
        assert!(Version::parse("01.2.3").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse("1.2.3-").is_none());
        let rc = Version::parse("1.0.0-rc.1");
        let release = Version::parse("1.0.0");
        assert!(rc < release);
        assert!(Version::parse("1.0.0-alpha.2") < Version::parse("1.0.0-alpha.10"));
        assert!(Version::parse("1.0.0-1") < Version::parse("1.0.0-alpha"));
        assert!(Version::parse("1.10.0") > Version::parse("1.9.9"));
        assert_eq!(Version::parse("1.0.0+build5"), Version::parse("1.0.0"));
    }

    #[test]
    fn floors_and_api_versions() {
        assert_eq!(parse_floor(">=0.1.0"), Some(Version::new(0, 1, 0)));
        assert_eq!(parse_floor(">= 2.0.1"), Some(Version::new(2, 0, 1)));
        assert!(parse_floor("0.1.0").is_none());
        assert!(parse_floor("^0.1.0").is_none());
        assert_eq!(parse_api("1.10"), Some((1, 10)));
        assert!(parse_api("1").is_none());
        assert!(parse_api("1.x").is_none());
    }
}
